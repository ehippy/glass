//! Notifications from other agents: an inbox of notes the mirror shows, chimes for, or says
//! out loud, depending on how urgent the sender says they are. The sender only describes
//! importance; how to deliver it is the mirror's call (what she's doing, quiet hours).
//!
//! Note text is only ever displayed or read aloud verbatim. It never reaches her as a request,
//! so a note can't make her do anything.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::hub::Hub;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// A quiet note on screen.
    Info,
    /// A note and a soft chime.
    Notice,
    /// A chime, and she says it right away.
    Urgent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub from: String,
    pub level: Level,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// A repeat with the same `from` + `key` replaces the earlier note instead of stacking.
    #[serde(default)]
    pub key: Option<String>,
    /// Urgent even during quiet hours.
    #[serde(default)]
    pub critical: bool,
    /// A picture with it (an agent's screenshot): the path of one of its sender's uploads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// She's said it out loud (spoken when urgent, mentioned after a conversation, or read out).
    #[serde(default)]
    pub told: bool,
    pub created_ms: u64,
    pub expires_ms: u64,
}

/// What a sender posts (HTTP body or MQTT payload).
#[derive(Debug, Deserialize)]
pub struct Incoming {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default = "default_level")]
    pub level: Level,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub key: Option<String>,
    /// Seconds until it's no longer relevant; default an hour, at most a week.
    #[serde(default)]
    pub ttl: Option<u64>,
    #[serde(default)]
    pub critical: bool,
    /// A picture the sender uploaded first (`PUT /api/pictures/<source>/<name>`): "@<name>".
    #[serde(default)]
    pub art: Option<String>,
    /// Required on MQTT (anyone on the LAN can publish there); HTTP sends it as a header.
    #[serde(default)]
    pub token: Option<String>,
}

fn default_level() -> Level {
    Level::Info
}

use crate::clock::now_ms;

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n { format!("{}\u{2026}", s.chars().take(n - 1).collect::<String>()) } else { s }
}

/// The inbox, shared by everything that takes notes in (HTTP, MQTT) and the voice session
/// that delivers them. Saved to disk on every change so notes survive a restart.
#[derive(Clone)]
pub struct Notifier {
    notes: Arc<Mutex<Vec<Note>>>,
    next_id: Arc<Mutex<u64>>,
    file: Option<PathBuf>,
    hub: Hub,
    /// New notes on their way to the voice session for chimes and speech (None without one).
    deliver: Option<mpsc::UnboundedSender<Note>>,
    /// Senders' uploaded pictures, once the widget store (which keeps them) is up.
    uploads: Arc<Mutex<Option<crate::uploads::Uploads>>>,
}

impl Notifier {
    pub fn new(hub: Hub, file: Option<PathBuf>) -> Self {
        let notes: Vec<Note> = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let next = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let n = Self {
            notes: Arc::new(Mutex::new(notes)),
            next_id: Arc::new(Mutex::new(next)),
            file,
            hub,
            deliver: None,
            uploads: Default::default(),
        };
        n.expire();
        n.publish();
        n
    }

    /// Lets notes carry their senders' uploaded pictures.
    pub fn use_uploads(&self, uploads: crate::uploads::Uploads) {
        *self.uploads.lock().unwrap() = Some(uploads);
    }

    /// Hands new notes to the voice session from now on.
    pub fn deliver_to(&mut self, tx: mpsc::UnboundedSender<Note>) {
        self.deliver = Some(tx);
    }

    /// Validates and stores a note; returns its id. `from` falls back to the MQTT topic's source.
    pub fn ingest(&self, n: Incoming, source: Option<&str>) -> Result<u64, String> {
        let title = clip(&n.title, 80);
        if title.is_empty() {
            return Err("title is required".into());
        }
        let from = clip(n.from.as_deref().or(source).unwrap_or("someone"), 24);
        let now = now_ms();
        let ttl = n.ttl.unwrap_or(3600).clamp(10, 7 * 24 * 3600);
        // only one of its own uploads, kept as long as the note
        let art = match n.art.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
            None => None,
            Some(a) => {
                match self.uploads.lock().unwrap().as_ref().and_then(|u| u.resolve(&from, a, now + ttl * 1000)) {
                    Some(found) => Some(found?),
                    None => return Err(
                        "art must be one of your uploaded pictures: \"@<name>\" (PUT /api/pictures/<source>/<name>)"
                            .into(),
                    ),
                }
            }
        };
        let note = Note {
            id: 0,
            from,
            level: n.level,
            title,
            body: clip(&n.body, 2000),
            key: n.key.map(|k| clip(&k, 64)),
            critical: n.critical,
            art,
            told: false,
            created_ms: now,
            expires_ms: now + ttl * 1000,
        };
        let note = {
            let mut notes = self.notes.lock().unwrap();
            let mut id = self.next_id.lock().unwrap();
            let note = Note { id: *id, ..note };
            *id += 1;
            if note.key.is_some() {
                notes.retain(|x| !(x.from == note.from && x.key == note.key));
            }
            notes.push(note.clone());
            note
        };
        tracing::info!("note #{} from {} ({:?}): {}", note.id, note.from, note.level, note.title);
        self.save();
        self.publish();
        if let Some(tx) = &self.deliver {
            let _ = tx.send(note.clone());
        }
        Ok(note.id)
    }

    /// Unexpired notes, most urgent first, newest first within a level.
    pub fn active(&self) -> Vec<Note> {
        let now = now_ms();
        let mut v: Vec<Note> = self.notes.lock().unwrap().iter().filter(|n| n.expires_ms > now).cloned().collect();
        v.sort_by_key(|n| (std::cmp::Reverse(n.level as u8), std::cmp::Reverse(n.created_ms)));
        v
    }

    /// Drops expired notes; returns whether any went.
    pub fn expire(&self) -> bool {
        let now = now_ms();
        let mut notes = self.notes.lock().unwrap();
        let before = notes.len();
        notes.retain(|n| n.expires_ms > now);
        let gone = notes.len() != before;
        drop(notes);
        if gone {
            self.save();
            self.publish();
        }
        gone
    }

    /// Dismisses notes: "all", an id, words from a note, or (empty) the most important one.
    /// Returns how many went.
    pub fn dismiss(&self, which: &str) -> usize {
        self.dismiss_from(None, which)
    }

    /// Like `dismiss`, but only among notes from `from` (None = anyone's).
    pub fn dismiss_from(&self, from: Option<&str>, which: &str) -> usize {
        let which = which.trim().to_lowercase();
        let target: Vec<u64> = {
            let active: Vec<Note> =
                self.active().into_iter().filter(|n| from.is_none_or(|f| n.from.eq_ignore_ascii_case(f))).collect();
            if which == "all" || which == "everything" {
                active.iter().map(|n| n.id).collect()
            } else if let Ok(id) = which.trim_start_matches('#').parse::<u64>() {
                vec![id]
            } else if which.is_empty() {
                active.first().map(|n| vec![n.id]).unwrap_or_default()
            } else {
                active
                    .iter()
                    .filter(|n| {
                        format!("{} {} {} {}", n.from, n.title, n.body, n.key.as_deref().unwrap_or_default())
                            .to_lowercase()
                            .contains(&which)
                    })
                    .map(|n| n.id)
                    .collect()
            }
        };
        let mut notes = self.notes.lock().unwrap();
        let before = notes.len();
        notes.retain(|n| !target.contains(&n.id));
        let gone = before - notes.len();
        drop(notes);
        if gone > 0 {
            self.save();
            self.publish();
        }
        gone
    }

    /// Notices and urgent notes she hasn't said out loud yet.
    pub fn untold(&self) -> Vec<Note> {
        self.active().into_iter().filter(|n| !n.told && n.level != Level::Info).collect()
    }

    pub fn mark_told(&self, ids: &[u64]) {
        let mut notes = self.notes.lock().unwrap();
        for n in notes.iter_mut().filter(|n| ids.contains(&n.id)) {
            n.told = true;
        }
        drop(notes);
        self.save();
    }

    /// What she reads out for "what did I miss": the notes themselves, verbatim.
    pub fn read_aloud(&self) -> String {
        let notes = self.active();
        self.mark_told(&notes.iter().map(|n| n.id).collect::<Vec<_>>());
        if notes.is_empty() {
            return "You're all caught up.".into();
        }
        let mut out = vec![if notes.len() == 1 { "One note.".to_string() } else { format!("{} notes.", notes.len()) }];
        for n in &notes {
            out.push(speakable(n));
        }
        out.join(" ")
    }

    fn publish(&self) {
        let notes: Vec<Value> = self
            .active()
            .iter()
            .map(|n| {
                let mut v = json!({"id": n.id, "from": n.from, "level": n.level, "title": n.title, "body": n.body});
                if let Some(art) = &n.art {
                    v["art"] = art.clone().into();
                }
                v
            })
            .collect();
        self.hub.send(json!({"t": "notes", "notes": notes}));
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let notes = self.notes.lock().unwrap().clone();
        if let Err(e) =
            serde_json::to_string_pretty(&notes).map_err(anyhow::Error::from).and_then(|t| Ok(std::fs::write(f, t)?))
        {
            tracing::warn!("notes {}: {e}", f.display());
        }
    }
}

/// How a note sounds when she says it.
pub fn speakable(n: &Note) -> String {
    let mut s = format!("{} says: {}", n.from, n.title.trim_end_matches(['.', '!']));
    s.push('.');
    if !n.body.is_empty() {
        s.push(' ');
        s.push_str(&n.body);
    }
    s
}

/// Whether `hhmm` (local time "HH:MM") falls in a "22:30-07:00" style window.
pub fn in_quiet_hours(window: &str, hhmm: &str) -> bool {
    let parse = |s: &str| -> Option<u32> {
        let (h, m) = s.trim().split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
    };
    let Some((a, b)) = window.split_once('-') else { return false };
    let (Some(a), Some(b), Some(t)) = (parse(a), parse(b), parse(hhmm)) else { return false };
    if a <= b { t >= a && t < b } else { t >= a || t < b }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str, level: Level, key: Option<&str>) -> Incoming {
        Incoming {
            from: Some("hermes".into()),
            level,
            title: title.into(),
            body: String::new(),
            key: key.map(String::from),
            ttl: None,
            critical: false,
            art: None,
            token: None,
        }
    }

    #[test]
    fn multi_sentence_bodies_survive_storage_and_display() {
        let hub = Hub::new();
        let n = Notifier::new(hub.clone(), None);
        let mut incoming = note("Ready for review", Level::Notice, None);
        incoming.body = "The build is ready. All checks passed. Please review the updated display. ".repeat(8);
        let expected = incoming.body.trim().to_string();
        n.ingest(incoming, None).unwrap();
        assert_eq!(n.active()[0].body, expected);
        let message = hub.snapshot().into_iter().find(|m| m.contains(r#""t":"notes""#)).unwrap();
        let display: Value = serde_json::from_str(&message).unwrap();
        assert_eq!(display["notes"][0]["body"], expected);
    }

    #[test]
    fn keys_replace_and_urgent_sorts_first() {
        let n = Notifier::new(Hub::new(), None);
        n.ingest(note("Build failed", Level::Notice, Some("build")), None).unwrap();
        n.ingest(note("Garage open", Level::Urgent, None), None).unwrap();
        n.ingest(note("Build failed again", Level::Notice, Some("build")), None).unwrap();
        let titles: Vec<String> = n.active().iter().map(|x| x.title.clone()).collect();
        assert_eq!(titles, ["Garage open", "Build failed again"]);
        assert_eq!(n.dismiss("build"), 1);
        assert_eq!(n.dismiss(""), 1);
        assert!(n.active().is_empty());
    }

    #[test]
    fn quiet_hours_wrap_midnight() {
        assert!(in_quiet_hours("22:30-07:00", "23:10"));
        assert!(in_quiet_hours("22:30-07:00", "06:59"));
        assert!(!in_quiet_hours("22:30-07:00", "12:00"));
        assert!(in_quiet_hours("13:00-14:00", "13:30"));
    }
}
