//! Everything she says without being asked, in one place: timers going off, urgent notes,
//! agent replies, "by the way, you have a note", greetings and /api/say.
//!
//! Arrival and speech are separate. On arrival (even mid-conversation) an announcement gets its
//! immediate effects (chime, a glitch, the timer screen) and, if it should be heard, a place in
//! the queue. The voice session takes the next item whenever she's free, most urgent first,
//! and checks once more that it should still be said.
//!
//! `policy` is the whole decision table for quiet hours and the screen being off.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::sync::Notify;

use crate::hub::Hub;
use crate::mqtt::RelayReply;
use crate::notify::{self, Level, Note};
use crate::timers;

/// What's being announced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Timer,
    Note {
        level: Level,
        critical: bool,
    },
    /// A reply from an agent the user messaged.
    AgentReply,
    /// The text of /api/say.
    Say,
    /// "By the way, Hermes left you a note", after a conversation.
    Mention,
    Greeting,
}

/// The state that decides how an announcement is delivered.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context {
    pub quiet_hours: bool,
    /// The screen is off: she was told to go dark (or timed out of ambient).
    pub off: bool,
}

/// How to deliver one announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    /// Chime as soon as it arrives, even mid-sentence.
    pub chime: bool,
    pub glitch: Option<&'static str>,
    /// Say it once she's free.
    pub speak: bool,
    /// Lower goes first.
    pub priority: u8,
    /// After speaking: stay awake for a follow-up ("got it", "tell him thanks") or go back to rest.
    pub then_listen: bool,
}

const SILENT: Delivery = Delivery { chime: false, glitch: None, speak: false, priority: u8::MAX, then_listen: false };

/// The rules, all of them.
///
/// | kind            | arrival             | spoken                                   |
/// |-----------------|---------------------|------------------------------------------|
/// | timer           | chime, pop          | always (you set it)                      |
/// | urgent note     | chime, pop          | unless quiet hours (critical: always); wakes the screen |
/// | notice note     | chime, quiver       | no; mentioned after the next conversation. No chime when off or quiet |
/// | info note       | -                   | no                                       |
/// | agent reply     | -                   | unless the screen is off (you asked; quiet hours don't apply) |
/// | /api/say        | -                   | always (the caller asked)                |
/// | mention         | -                   | only mid-conversation                    |
/// | greeting        | -                   | unless the screen is off                 |
pub fn policy(kind: Kind, cx: Context) -> Delivery {
    match kind {
        Kind::Timer => Delivery { chime: true, glitch: Some("pop"), speak: true, priority: 0, then_listen: false },
        Kind::Note { level: Level::Urgent, critical } => Delivery {
            chime: true,
            glitch: Some("pop"),
            speak: !cx.quiet_hours || critical,
            priority: 1,
            then_listen: true,
        },
        Kind::Note { level: Level::Notice, .. } => {
            let audible = !cx.quiet_hours && !cx.off;
            Delivery { chime: audible, glitch: (!cx.off).then_some("quiver"), ..SILENT }
        }
        Kind::Note { level: Level::Info, .. } => SILENT,
        Kind::Say => Delivery { speak: true, priority: 2, ..SILENT },
        Kind::AgentReply => Delivery { speak: !cx.off, priority: 3, then_listen: true, ..SILENT },
        Kind::Greeting => Delivery { speak: !cx.off, priority: 4, ..SILENT },
        Kind::Mention => Delivery { speak: true, priority: 5, then_listen: true, ..SILENT },
    }
}

/// A queued announcement.
#[derive(Debug, Clone)]
pub struct Item {
    pub kind: Kind,
    /// What to say; a mention is worded when it's delivered, from the notes still untold then.
    pub lines: Vec<String>,
    pub delivery: Delivery,
    /// The note this says, so it can be marked as told.
    pub note: Option<u64>,
    /// The agent whose reply this is (the page streams it in from that agent's side).
    pub agent: Option<String>,
    /// Dropped if it can't be said by then (a greeting for a page that loaded a while ago).
    pub stale_after: Option<Instant>,
    seq: u64,
}

/// What an announcement is about, beyond its kind.
#[derive(Default)]
struct Tag {
    note: Option<u64>,
    agent: Option<String>,
    stale_after: Option<Duration>,
}

/// Plays the arrival chime; the real one goes through the speaker's alert channel.
pub type Chime = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Announcer {
    queue: Arc<Mutex<Vec<Item>>>,
    ready: Arc<Notify>,
    seq: Arc<AtomicU64>,
    hub: Hub,
    chime: Chime,
    log: Option<crate::turnlog::TurnLog>,
}

impl Announcer {
    pub fn new(hub: Hub, chime: Chime, log: Option<crate::turnlog::TurnLog>) -> Self {
        Self { queue: Default::default(), ready: Default::default(), seq: Default::default(), hub, chime, log }
    }

    /// Applies the arrival effects and queues the spoken part, if any. Returns whether it'll be said.
    fn arrive(&self, kind: Kind, cx: Context, lines: Vec<String>, tag: Tag) -> bool {
        let d = policy(kind, cx);
        if let Some(kind) = d.glitch {
            self.hub.send(json!({"t": "glitch", "kind": kind}));
        }
        if d.chime {
            (self.chime)();
        }
        if d.speak {
            let seq = self.seq.fetch_add(1, Ordering::Relaxed);
            let stale_after = tag.stale_after.map(|s| Instant::now() + s);
            self.queue.lock().unwrap().push(Item {
                kind,
                lines,
                delivery: d,
                note: tag.note,
                agent: tag.agent,
                stale_after,
                seq,
            });
            self.ready.notify_one();
        }
        d.speak
    }

    pub fn timer_done(&self, t: &timers::Timer) {
        tracing::info!("timer done: {}", t.label);
        self.hub.send(json!({"t": "show", "scene": "timer", "hold": 8, "done": t.label}));
        let mut line = timers::label_phrase(&t.label);
        if let Some(first) = line.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        self.arrive(Kind::Timer, Context::default(), vec![format!("{line} is done!")], Tag::default());
    }

    pub fn note(&self, note: &Note, cx: Context) {
        let kind = Kind::Note { level: note.level, critical: note.critical };
        let d = policy(kind, cx);
        if let Some(log) = &self.log {
            let delivery = if d.speak {
                "spoken"
            } else if d.chime {
                "chimed"
            } else {
                "shown"
            };
            log.write(
                json!({"path": "note", "from": note.from, "level": note.level, "title": note.title, "body": note.body,
                "critical": note.critical, "quiet_hours": cx.quiet_hours, "screen_off": cx.off, "delivery": delivery}),
            );
        }
        self.arrive(kind, cx, vec![notify::speakable(note)], Tag { note: Some(note.id), ..Tag::default() });
    }

    /// Returns whether the reply will be said (it's in the conversation either way).
    pub fn agent_reply(&self, reply: &RelayReply, cx: Context) -> bool {
        let tag = Tag { agent: Some(reply.from.clone()), ..Tag::default() };
        reply.announce
            && self.arrive(
                Kind::AgentReply,
                cx,
                vec![crate::relay::announce(&reply.from, &reply.text, reply.error)],
                tag,
            )
    }

    pub fn say(&self, text: String) {
        self.arrive(Kind::Say, Context::default(), vec![text], Tag::default());
    }

    pub fn greeting(&self, line: &str, cx: Context) {
        self.arrive(
            Kind::Greeting,
            cx,
            vec![line.to_string()],
            Tag { stale_after: Some(Duration::from_secs(5)), ..Tag::default() },
        );
    }

    /// Queues "by the way, ..." for after the current exchange; worded at delivery.
    pub fn mention_notes(&self) {
        if !self.queue.lock().unwrap().iter().any(|i| i.kind == Kind::Mention) {
            self.arrive(Kind::Mention, Context::default(), Vec::new(), Tag::default());
        }
    }

    /// The most urgent item still worth saying, oldest first among equals.
    pub fn next(&self) -> Option<Item> {
        let mut q = self.queue.lock().unwrap();
        let now = Instant::now();
        q.retain(|i| i.stale_after.is_none_or(|t| t > now));
        let at = (0..q.len()).min_by_key(|&i| (q[i].delivery.priority, q[i].seq))?;
        Some(q.remove(at))
    }

    /// Resolves when something has been queued since the last call.
    pub async fn ready(&self) {
        self.ready.notified().await;
    }
}

/// How she words the notes she hasn't mentioned yet; None when there's nothing new.
pub fn mention_line(untold: &[Note]) -> Option<String> {
    match untold {
        [] => None,
        [n] => Some(format!("By the way, {} left you a note.", n.from)),
        many => Some(format!("By the way, you have {} new notes.", many.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Context = Context { quiet_hours: false, off: false };
    const NIGHT: Context = Context { quiet_hours: true, off: false };
    const OFF: Context = Context { quiet_hours: false, off: true };

    fn note(level: Level, critical: bool) -> Kind {
        Kind::Note { level, critical }
    }

    #[test]
    fn urgent_notes_respect_quiet_hours_unless_critical() {
        assert!(policy(note(Level::Urgent, false), DAY).speak);
        assert!(policy(note(Level::Urgent, false), OFF).speak, "urgent wakes the screen");
        let night = policy(note(Level::Urgent, false), NIGHT);
        assert!(night.chime && !night.speak);
        assert!(policy(note(Level::Urgent, true), NIGHT).speak);
    }

    #[test]
    fn notices_and_info_never_speak() {
        assert!(policy(note(Level::Notice, false), DAY).chime);
        assert!(!policy(note(Level::Notice, false), NIGHT).chime);
        assert_eq!(policy(note(Level::Notice, false), OFF), SILENT);
        assert_eq!(policy(note(Level::Info, false), DAY), SILENT);
    }

    #[test]
    fn replies_are_kept_quiet_only_when_off() {
        assert!(policy(Kind::AgentReply, NIGHT).speak);
        assert!(!policy(Kind::AgentReply, OFF).speak);
        assert!(!policy(Kind::Greeting, OFF).speak);
        assert!(policy(Kind::Timer, Context { quiet_hours: true, off: true }).speak);
    }

    fn announcer(chimes: Arc<AtomicU64>) -> Announcer {
        Announcer::new(
            Hub::new(),
            Arc::new(move || {
                chimes.fetch_add(1, Ordering::Relaxed);
            }),
            None,
        )
    }

    #[test]
    fn most_urgent_goes_first_then_oldest() {
        let chimes = Arc::new(AtomicU64::new(0));
        let a = announcer(chimes.clone());
        a.greeting("Hi again!", DAY);
        a.say("first say".into());
        a.mention_notes();
        a.mention_notes();
        a.say("second say".into());
        a.timer_done(&timers::Timer { label: "pasta".into(), ends: Instant::now(), total: Duration::from_secs(60) });
        let order: Vec<String> = std::iter::from_fn(|| a.next())
            .map(|i| i.lines.first().cloned().unwrap_or_else(|| "(mention)".into()))
            .collect();
        assert_eq!(order, ["The pasta timer is done!", "first say", "second say", "Hi again!", "(mention)"]);
        assert_eq!(chimes.load(Ordering::Relaxed), 1, "only the timer chimed");
    }

    #[test]
    fn stale_greetings_are_dropped() {
        let a = announcer(Default::default());
        a.greeting("Hi again!", DAY);
        a.queue.lock().unwrap()[0].stale_after = Some(Instant::now() - Duration::from_secs(1));
        assert!(a.next().is_none());
    }

    #[test]
    fn mentions_name_the_sender_or_count() {
        let n = |from: &str| Note {
            id: 1,
            from: from.into(),
            level: Level::Notice,
            title: "t".into(),
            body: String::new(),
            key: None,
            critical: false,
            art: None,
            told: false,
            created_ms: 0,
            expires_ms: u64::MAX,
        };
        assert_eq!(mention_line(&[]), None);
        assert_eq!(mention_line(&[n("hermes")]).unwrap(), "By the way, hermes left you a note.");
        assert_eq!(mention_line(&[n("a"), n("b")]).unwrap(), "By the way, you have 2 new notes.");
    }
}
