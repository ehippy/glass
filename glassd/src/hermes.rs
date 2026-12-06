//! Hermes, the agent that looks after the mirror from the same Pi (its default profile), and the
//! way she hands it things: a question she waits a little for, or an errand it goes off and does.
//!
//! Each handoff is a run on Hermes's API server (`POST /v1/runs`, or `/p/<profile>/v1/runs`), all in one session
//! so Hermes remembers what she's asked before. A run that finishes while she waits is answered on
//! the spot; one still going is followed here, and its answer arrives later through the agent
//! reply queue, so it's announced like any agent's reply (quiet hours and all) and "what did Hermes
//! say?" finds it. Hermes reaches the household's other machines itself, as peers.
//!
//! The `glass/hermes` widget shows live work and recent handoff outcomes.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::clock::now_ms;
use crate::mqtt::{RelayReply, Replies};

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    /// Hermes's API server, e.g. "http://100.64.0.2:8642". Empty: no Hermes.
    pub url: String,
    /// The Hermes profile that is the mirror's seat; empty for the default profile (since
    /// 2026-12-03), which the API server serves at its root.
    pub profile: String,
    /// A private file holding the API server's key (API_SERVER_KEY), on its first line.
    pub key_file: Option<PathBuf>,
    /// How Hermes should take what he says (its run's instructions), re-read for every message;
    /// unset or unreadable: the plain spoken-answer default (`INSTRUCTIONS`).
    pub instructions_file: Option<PathBuf>,
    /// The Hermes session her questions share, so it remembers the conversation (tasks get their own).
    pub session: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { url: String::new(), profile: String::new(), key_file: None, instructions_file: None, session: "glass-voice".into() }
    }
}

/// How to frame what he said for Hermes: it's read aloud, and what Hermes may do about the glass.
const INSTRUCTIONS: &str = "Patrick is talking to you through the voice assistant of the glass, his smart \
mirror, and she reads your reply aloud. Answer in one to three short spoken sentences: no markdown, lists, \
links, code or file paths. After the spoken answer, add a final line starting with Widget title: followed by \
a plain 3–6 word description of the concrete result, up to 44 characters. Use a result only if you did that \
work. If you opened an issue, investigated, or are waiting, name that outcome instead. For questions, title \
the answer's subject. This last line is displayed silently.";

/// Wait for a question's answer, or hand back at once and announce it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Ask,
    Task,
}

/// One handoff, for the widget.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Job {
    run: String,
    title: String,
    request: Option<String>,
    started_ms: u64,
    done_ms: Option<u64>,
    outcome: Option<Outcome>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Outcome {
    Completed(Option<String>),
    Failed,
    Unconfirmed,
}

/// One of Hermes's scheduled jobs, as its API reports it.
#[derive(Clone, Debug, PartialEq)]
struct Check {
    name: String,
    live: bool,
    failed: bool,
}

#[derive(Debug)]
struct DesktopTurn {
    session: String,
    title: String,
    started_ms: u64,
    tools: Option<u64>,
    tokens: Option<u64>,
}

#[derive(Default)]
struct Board {
    jobs: Vec<Job>,
    checks: Vec<Check>,
    desktop_turns: Vec<DesktopTurn>,
    /// None until the first poll.
    reachable: Option<bool>,
}

#[derive(Clone)]
pub struct Hermes {
    cfg: Config,
    key: Option<String>,
    http: reqwest::Client,
    board: Arc<Mutex<Board>>,
    history_file: Option<PathBuf>,
    replies: Replies,
    /// Wakes the widget loop when a handoff starts or ends.
    changed: Arc<tokio::sync::Notify>,
    seq: Arc<AtomicU64>,
}

const TERMINAL: [&str; 4] = ["completed", "failed", "cancelled", "interrupted"];
/// How long a finished handoff stays on the widget.
const SHOW_DONE_MS: u64 = 60 * 60 * 1000;
/// How long a background handoff is followed before she gives up on it.
const FOLLOW_FOR: Duration = Duration::from_secs(45 * 60);

impl Hermes {
    pub fn new(cfg: Config, replies: Replies, history_file: Option<PathBuf>) -> Self {
        let key = cfg
            .key_file
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
            .filter(|k| !k.is_empty());
        if !cfg.url.is_empty() && key.is_none() {
            tracing::warn!("hermes: url set but no key in {:?}", cfg.key_file);
        }
        let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().unwrap_or_default();
        let mut board = Board::default();
        if let Some(file) = &history_file {
            match std::fs::read(file) {
                Ok(data) => match serde_json::from_slice(&data) {
                    Ok(jobs) => board.jobs = jobs,
                    Err(e) => tracing::warn!("hermes: reading history {file:?}: {e}"),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!("hermes: reading history {file:?}: {e}"),
            }
        }
        Self {
            cfg,
            key,
            http,
            board: Arc::new(Mutex::new(board)),
            history_file,
            replies,
            changed: Default::default(),
            seq: Default::default(),
        }
    }

    fn save_jobs(&self, jobs: &[Job]) {
        if let Some(file) = &self.history_file {
            let result = (|| -> anyhow::Result<()> {
                let tmp = file.with_extension("json.tmp");
                let mut writer =
                    std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
                serde_json::to_writer(&mut writer, jobs)?;
                writer.flush()?;
                writer.sync_all()?;
                std::fs::rename(tmp, file)?;
                let parent = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                std::fs::File::open(parent)?.sync_all()?;
                Ok(())
            })();
            if let Err(e) = result {
                tracing::warn!("hermes: saving history {file:?}: {e}");
            }
        }
    }

    fn add_job(&self, job: Job) {
        let mut board = self.board.lock().unwrap();
        board.jobs.push(job);
        self.save_jobs(&board.jobs);
    }

    fn unfinished(&self) -> Vec<Job> {
        self.board.lock().unwrap().jobs.iter().filter(|job| job.done_ms.is_none()).cloned().collect()
    }

    pub fn start(&self, widgets: crate::widgets::Widgets) {
        if !self.enabled() {
            return;
        }
        for job in self.unfinished() {
            tokio::spawn(self.clone().follow(job));
        }
        tokio::spawn(run(self.clone(), widgets));
    }

    pub fn enabled(&self) -> bool {
        !self.cfg.url.is_empty() && self.key.is_some()
    }

    fn endpoint(&self, path: &str) -> String {
        let url = self.cfg.url.trim_end_matches('/');
        match self.cfg.profile.as_str() {
            "" => format!("{url}{path}"),
            profile => format!("{url}/p/{profile}{path}"),
        }
    }

    async fn call(&self, req: reqwest::RequestBuilder) -> anyhow::Result<Value> {
        let resp = req.bearer_auth(self.key.as_deref().unwrap_or_default()).send().await?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        anyhow::ensure!(
            status.is_success(),
            "HTTP {status}: {}",
            body["error"]["message"].as_str().or(body["error"].as_str()).unwrap_or("")
        );
        Ok(body)
    }

    async fn status(&self, run: &str) -> anyhow::Result<Value> {
        self.call(self.http.get(self.endpoint(&format!("/v1/runs/{run}")))).await
    }

    /// Hands `text` (his words, with whatever context Hermes needs) to Hermes. Returns what she
    /// says: the answer, or that it's coming. Failures start with "error".
    pub async fn delegate(&self, text: &str, mode: Mode, title: Option<&str>) -> String {
        if !self.enabled() {
            return "error: Hermes isn't set up on this mirror".into();
        }
        let text = text.trim();
        if text.is_empty() {
            return "error: nothing to hand Hermes".into();
        }
        // questions share one session so Hermes follows the conversation; each task gets its own, so
        // a long piece of work never holds up the next question behind it
        let session = match mode {
            Mode::Ask => self.cfg.session.clone(),
            Mode::Task => format!("{}-task-{}", self.cfg.session, now_ms()),
        };
        let instructions = self.cfg.instructions_file.as_deref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| INSTRUCTIONS.to_string());
        let body = json!({"input": format!("Patrick, by voice: \"{text}\""), "instructions": instructions,
            "session_id": session});
        let key = format!("glass-{}-{}", now_ms(), self.seq.fetch_add(1, Ordering::Relaxed));
        let started =
            self.call(self.http.post(self.endpoint("/v1/runs")).header("Idempotency-Key", key).json(&body)).await;
        let run = match started {
            Ok(v) => match v["run_id"].as_str() {
                Some(r) => r.to_string(),
                None => return "error: Hermes didn't start it".into(),
            },
            Err(e) => {
                tracing::warn!("hermes: starting a run: {e:#}");
                self.set_reachable(false);
                return "error: Hermes isn't answering right now".into();
            }
        };
        tracing::info!("hermes: run {run} ({mode:?}): {text}");
        let job = Job {
            run: run.clone(),
            title: title.and_then(row_title).unwrap_or_else(|| clip(&gist(text), 44)),
            request: Some(text.to_string()),
            started_ms: now_ms(),
            done_ms: None,
            outcome: None,
        };
        self.add_job(job.clone());
        self.set_reachable(true);
        self.changed.notify_one();

        // no waiting on it: the widget shows the work, and the answer is announced when it comes
        tokio::spawn(self.clone().follow(job));
        "Sent to Hermes. His answer is announced on its own when it comes; don't wait for it or say anything more."
            .into()
    }

    /// The run's answer once it's over (and the widget updated); None while it's still going.
    fn finished(&self, run: &str, s: &Value) -> Option<Result<String, String>> {
        let status = s["status"].as_str().unwrap_or("");
        if !TERMINAL.contains(&status) {
            return None;
        }
        let outcome = if status == "completed" {
            let output = s["output"].as_str().unwrap_or_default();
            let (spoken, title) = run_reply(output);
            self.record_outcome(run, Outcome::Completed(title));
            Ok(if spoken.is_empty() { "Done.".into() } else { spoken.into() })
        } else {
            self.record_outcome(run, Outcome::Failed);
            Err(s["error"]
                .as_str()
                .map(|e| format!("couldn't finish it: {e}"))
                .unwrap_or_else(|| format!("stopped ({status})")))
        };
        Some(outcome)
    }

    fn record_outcome(&self, run: &str, outcome: Outcome) {
        let mut board = self.board.lock().unwrap();
        if let Some(job) = board.jobs.iter_mut().find(|j| j.run == run) {
            job.done_ms = Some(now_ms());
            job.outcome = Some(outcome);
            job.request = None;
            self.save_jobs(&board.jobs);
        }
        self.changed.notify_one();
    }

    /// Polls a run she stopped waiting for; its answer goes into the agent reply queue.
    async fn follow(self, job: Job) {
        let Job { run, title, request, started_ms, .. } = job;
        let result = loop {
            // Check once even if the deadline passed while glassd was down.
            match self.status(&run).await {
                Ok(s) => {
                    if let Some(done) = self.finished(&run, &s) {
                        break done;
                    }
                }
                Err(e) => tracing::debug!("hermes: polling {run}: {e:#}"),
            }
            if Duration::from_millis(now_ms().saturating_sub(started_ms)) >= FOLLOW_FOR {
                self.record_outcome(&run, Outcome::Unconfirmed);
                break Err("took too long; I stopped waiting".to_string());
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        };
        let (text, error) = match result {
            Ok(t) => (t, false),
            Err(e) => (e, true),
        };
        tracing::info!("hermes: run {run} answered ({}): {text}", if error { "error" } else { "ok" });
        self.replies.push(RelayReply {
            id: run,
            from: "hermes".into(),
            text,
            request: request.unwrap_or(title),
            error,
            announce: true,
        });
    }

    fn set_reachable(&self, up: bool) {
        self.board.lock().unwrap().reachable = Some(up);
    }

    /// Reads Hermes's scheduled jobs (and whether it's up) for the widget.
    async fn poll_checks(&self) {
        match self.call(self.http.get(self.endpoint("/api/jobs"))).await {
            Ok(v) => {
                let checks = v["jobs"]
                    .as_array()
                    .map(|jobs| {
                        jobs.iter()
                            .filter(|j| j["enabled"] != false)
                            .map(check)
                            .filter(|c| c.live || c.failed)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut b = self.board.lock().unwrap();
                b.checks = checks;
                b.reachable = Some(true);
            }
            Err(e) => {
                tracing::debug!("hermes: jobs: {e:#}");
                self.set_reachable(false);
            }
        }
    }

    /// The Desktop journal carries prompts, so deserialize only the turn's identity and timing.
    async fn poll_desktop_turns(&self) {
        let Some(mut home) = std::env::var_os("HOME").map(PathBuf::from).map(|p| p.join(".hermes")) else { return };
        if !self.cfg.profile.is_empty() {
            home = home.join("profiles").join(&self.cfg.profile);
        }
        let markers = std::fs::read(home.join("desktop/interrupted_turns.json"));
        let leases = std::fs::read(home.join("runtime/active_sessions.json"));
        let mut turns = match (markers, leases) {
            (Ok(markers), Ok(leases)) => {
                desktop_turns(&markers, &leases, now_ms(), |pid| Path::new("/proc").join(pid.to_string()).is_dir())
            }
            _ => Vec::new(),
        };
        if !turns.is_empty()
            && let Ok(list) = self.call(self.http.get(self.endpoint("/api/sessions?limit=50"))).await
        {
            for turn in &mut turns {
                if let Some(row) = list["data"].as_array().into_iter().flatten().find(|row| row["id"] == turn.session) {
                    if let Some(title) = row["title"].as_str().and_then(row_title) {
                        turn.title = title;
                    }
                    turn.tools = row["tool_call_count"].as_u64();
                    turn.tokens = match (row["input_tokens"].as_u64(), row["output_tokens"].as_u64()) {
                        (Some(input), Some(output)) => Some(input.saturating_add(output)),
                        _ => None,
                    };
                }
            }
        }
        self.board.lock().unwrap().desktop_turns = turns;
    }

    /// The widget's contents now, and whether anything is underway.
    fn widget(&self, now: u64) -> Value {
        let mut b = self.board.lock().unwrap();
        let count = b.jobs.len();
        b.jobs.retain(|j| j.done_ms.is_none_or(|d| now.saturating_sub(d) < SHOW_DONE_MS));
        if b.jobs.len() != count {
            self.save_jobs(&b.jobs);
        }
        let mut items = Vec::new();
        if b.reachable == Some(false) {
            items.push(json!({"text": "Hermes isn't answering", "state": "warn"}));
        }
        let live_jobs = b.jobs.iter().rev().filter(|j| j.done_ms.is_none());
        for job in live_jobs {
            items.push(json!({"text": job.title, "value": format!("Working · {}", duration(now.saturating_sub(job.started_ms))), "state": "running"}));
        }
        for turn in &b.desktop_turns {
            let elapsed = duration(now.saturating_sub(turn.started_ms));
            items.push(json!({"text": turn.title, "value": format!("{elapsed} active"), "state": "running"}));
            let counts: Vec<_> = [
                turn.tools.map(|n| format!("{} tool calls", crate::widgets::thousands(n as f64))),
                turn.tokens.map(|n| format!("{} tokens", crate::widgets::thousands(n as f64))),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !counts.is_empty() {
                items.push(json!({"text": counts.join(" · "), "state": "idle"}));
            }
        }
        let busy = items.iter().any(|row| row["state"] == "running") || b.checks.iter().any(|check| check.live);
        for check in b.checks.iter().filter(|check| check.live) {
            items.push(json!({"text": clip(&check.name, 44), "value": "running", "state": "running"}));
        }
        let mut recent: Vec<_> = b.jobs.iter().filter_map(|job| job.done_ms.map(|done| (done, job))).collect();
        recent.sort_by_key(|(done, _)| std::cmp::Reverse(*done));
        for (done, job) in recent {
            let (text, status, state) = match &job.outcome {
                Some(Outcome::Completed(title)) => (title.as_deref().unwrap_or(&job.title), "Done", "ok"),
                Some(Outcome::Failed) => (&*job.title, "Stopped", "warn"),
                _ => (&*job.title, "Unconfirmed", "warn"),
            };
            let value = format!("{status} · {}", duration(done.saturating_sub(job.started_ms)));
            items.push(json!({"text": text, "value": value, "state": state}));
        }
        for check in b.checks.iter().filter(|check| check.failed && !check.live) {
            items.push(json!({"text": clip(&check.name, 44), "value": "last run failed", "state": "warn"}));
        }
        if items.is_empty() {
            items.push(json!({"text": "No recent activity", "state": "idle"}));
        }
        items.truncate(12);
        json!({"kind": "list", "label": "Hermes", "items": items, "icon": "robot", "ttl": 120, "size": "medium",
            "tier": if busy { "activity" } else { "ambient" }})
    }
}

fn desktop_turns(markers: &[u8], leases: &[u8], now: u64, alive: impl Fn(u32) -> bool) -> Vec<DesktopTurn> {
    #[derive(serde::Deserialize)]
    struct Marker {
        writer_pid: u32,
        writer_start_time: Option<f64>,
        started_at: f64,
        notification_category: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Lease {
        session_id: String,
        pid: u32,
        process_start_time: Option<f64>,
    }
    #[derive(serde::Deserialize)]
    struct Registry {
        entries: Vec<Lease>,
    }
    let Ok(markers) = serde_json::from_slice::<std::collections::BTreeMap<String, Marker>>(markers) else {
        return Vec::new();
    };
    let Ok(leases) = serde_json::from_slice::<Registry>(leases) else { return Vec::new() };
    let mut turns = Vec::new();
    for (session, marker) in markers {
        let started_ms = (marker.started_at * 1_000.0) as u64;
        if started_ms == 0 || started_ms > now || marker.notification_category.as_deref() == Some("diagnostic") {
            continue;
        }
        let leased = leases.entries.iter().any(|lease| {
            lease.session_id == session
                && lease.pid == marker.writer_pid
                && lease.process_start_time == marker.writer_start_time
                && alive(lease.pid)
        });
        if leased {
            turns.push(DesktopTurn {
                session,
                title: "Hermes Desktop turn".into(),
                started_ms,
                tools: None,
                tokens: None,
            });
        }
    }
    turns.sort_by_key(|turn| std::cmp::Reverse(turn.started_ms));
    turns
}

/// Display name for a running scheduled job.
fn check(j: &Value) -> Check {
    let name = j["name"].as_str().unwrap_or("Scheduled check").replace(['-', '_'], " ");
    let name = name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect();
    Check { name, live: !j["live_execution"].is_null(), failed: j["last_status"].as_str().is_some_and(|s| s != "ok") }
}

fn duration(ms: u64) -> String {
    if ms < 60_000 { format!("{}s", ms / 1_000) } else { format!("{}m", ms / 60_000) }
}

fn row_title(text: &str) -> Option<String> {
    let title = clip(text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '.' | '`')), 44);
    (!title.is_empty()).then_some(title)
}

fn run_reply(output: &str) -> (&str, Option<String>) {
    let output = output.trim();
    let (spoken, last) = output.rsplit_once('\n').unwrap_or(("", output));
    let title = last.trim().strip_prefix("Widget title:");
    match title {
        Some(title) => (spoken.trim(), row_title(title)),
        None => (output, None),
    }
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n { format!("{}\u{2026}", s.chars().take(n - 1).collect::<String>().trim_end()) } else { s }
}

/// Keeps the `glass/hermes` widget current: on every handoff, and every 30 s for Hermes's checks.
async fn run(hermes: Hermes, widgets: crate::widgets::Widgets) {
    let mut last_poll = None::<tokio::time::Instant>;
    let mut last_sent = Value::Null;
    loop {
        if last_poll.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
            tokio::join!(hermes.poll_checks(), hermes.poll_desktop_turns());
            last_poll = Some(tokio::time::Instant::now());
        }
        let data = hermes.widget(now_ms());
        // the minutes on a running handoff tick, so it's re-sent while anything runs
        if data != last_sent
            || data["tier"] == "activity"
            || last_poll.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            match serde_json::from_value(data.clone())
                .map_err(|e| e.to_string())
                .and_then(|w| widgets.put_live("glass", "hermes", w))
            {
                Ok(_) => last_sent = data,
                Err(e) => tracing::warn!("hermes widget: {e}"),
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(15), hermes.changed.notified()).await;
    }
}

/// What a handoff was about, for its row: without the "tell Hermes that" it was asked with
/// (the rows read "tell hermes that when we're worki…", three alike, on 2026-12-03).
fn gist(what: &str) -> String {
    let mut t = what.trim();
    let lower = t.to_lowercase();
    for lead in ["all right", "alright", "okay", "ok", "so", "albedo", "please"] {
        if lower.starts_with(&format!("{lead} ")) || lower.starts_with(&format!("{lead},")) {
            t = t[lead.len()..].trim_start_matches([',', ' ']);
            break;
        }
    }
    let lower = t.to_lowercase();
    for lead in [
        "tell hermes that",
        "tell hermes to",
        "tell hermes",
        "ask hermes to",
        "ask hermes",
        "have hermes",
        "hermes,",
        "hermes",
    ] {
        if lower.starts_with(lead) {
            t = t[lead.len()..].trim_start_matches([',', ':', ' ']);
            break;
        }
    }
    let lower = t.to_ascii_lowercase();
    for lead in ["patrick says", "patrick said", "patrick, by voice:"] {
        if let Some(rest) = lower.strip_prefix(lead).filter(|r| r.starts_with([' ', ':', ','])) {
            t = t[t.len() - rest.len()..].trim_start_matches([' ', ':', ',', '"']);
            break;
        }
    }
    let mut c = t.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => what.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hermes() -> Hermes {
        Hermes::new(Config::default(), Replies::new(None), None)
    }

    #[test]
    fn the_default_profile_is_served_at_the_root() {
        let mut cfg = Config { url: "http://pi:8642/".into(), ..Config::default() };
        let h = Hermes::new(cfg.clone(), Replies::new(None), None);
        assert_eq!(h.endpoint("/v1/runs"), "http://pi:8642/v1/runs");
        cfg.profile = "glass".into();
        let h = Hermes::new(cfg, Replies::new(None), None);
        assert_eq!(h.endpoint("/api/jobs"), "http://pi:8642/p/glass/api/jobs");
    }

    #[test]
    fn a_handoff_row_says_what_it_was_about() {
        assert_eq!(gist("all right tell hermes that when we're working with scenes"), "When we're working with scenes");
        assert_eq!(gist("ask hermes which scheduled checks it runs"), "Which scheduled checks it runs");
        assert_eq!(gist("Look into why the weather is wrong"), "Look into why the weather is wrong");
        assert_eq!(gist("tell hermes"), "tell hermes");
    }

    #[test]
    fn live_work_precedes_recent_outcomes_in_completion_order() {
        let h = hermes();
        let now = 10_000_000;
        {
            let mut b = h.board.lock().unwrap();
            b.jobs.push(Job {
                run: "a".into(),
                title: "Weather".into(),
                request: None,
                started_ms: now - 240_000,
                done_ms: Some(now - 60_000),
                outcome: Some(Outcome::Completed(Some("Fixed the forecast".into()))),
            });
            b.jobs.push(Job {
                run: "b".into(),
                title: "Resize the clock".into(),
                request: None,
                started_ms: now - 180_000,
                done_ms: None,
                outcome: None,
            });
            b.jobs.push(Job {
                run: "c".into(),
                title: "Old work".into(),
                request: None,
                started_ms: 0,
                done_ms: Some(now - SHOW_DONE_MS - 1),
                outcome: Some(Outcome::Completed(None)),
            });
            b.jobs.push(Job {
                run: "d".into(),
                title: "Camera voice control".into(),
                request: None,
                started_ms: now - 240_000,
                done_ms: Some(now - 120_000),
                outcome: Some(Outcome::Failed),
            });
            b.checks.push(check(&json!({"name":"glass-watch","live_execution":{"pid":1}})));
            b.checks.push(check(&json!({"name":"glass-tender","last_status":"error"})));
        }
        let w = h.widget(now);
        assert_eq!(
            w["items"],
            json!([
                {"text": "Resize the clock", "value": "Working · 3m", "state": "running"},
                {"text": "Glass watch", "value": "running", "state": "running"},
                {"text": "Fixed the forecast", "value": "Done · 3m", "state": "ok"},
                {"text": "Camera voice control", "value": "Stopped · 2m", "state": "warn"},
                {"text": "Glass tender", "value": "last run failed", "state": "warn"},
            ])
        );
        assert_eq!(w["tier"], "activity");
        assert!(serde_json::from_value::<crate::widgets::Incoming>(w).is_ok());
    }

    #[test]
    fn an_unreachable_hermes_says_so_and_rests() {
        let h = hermes();
        h.set_reachable(false);
        let w = h.widget(1);
        assert_eq!(w["items"][0]["text"], "Hermes isn't answering");
        assert_eq!(w["tier"], "ambient");
    }

    #[test]
    fn only_live_desktop_turns_keep_the_widget_active() {
        let markers = br#"{
            "working":{"writer_pid":12,"writer_start_time":5.0,"started_at":60,"prompt":"private"},
            "dead":{"writer_pid":13,"writer_start_time":6.0,"started_at":60},
            "reused":{"writer_pid":12,"writer_start_time":3.0,"started_at":60},
            "diagnostic":{"writer_pid":12,"writer_start_time":5.0,"started_at":60,"notification_category":"diagnostic"},
            "orphan":{"writer_pid":12,"writer_start_time":5.0,"started_at":60}
        }"#;
        let leases = br#"{"entries":[
            {"session_id":"working","pid":12,"process_start_time":5.0},
            {"session_id":"dead","pid":13,"process_start_time":6.0},
            {"session_id":"reused","pid":12,"process_start_time":5.0},
            {"session_id":"diagnostic","pid":12,"process_start_time":5.0}
        ]}"#;
        let h = hermes();
        h.board.lock().unwrap().desktop_turns = desktop_turns(markers, leases, 180_000, |pid| pid == 12);
        let w = h.widget(180_000);
        assert_eq!(w["tier"], "activity");
        assert_eq!(w["items"], json!([{"text":"Hermes Desktop turn","value":"2m active","state":"running"}]));
        {
            let mut board = h.board.lock().unwrap();
            board.desktop_turns[0].title = "Camera voice control".into();
            board.desktop_turns[0].tools = Some(186);
            board.desktop_turns[0].tokens = Some(1_200_000);
        }
        let w = h.widget(780_000);
        assert_eq!(
            w["items"],
            json!([
                {"text":"Camera voice control","value":"12m active","state":"running"},
                {"text":"186 tool calls · 1.2M tokens","state":"idle"},
            ])
        );
        assert!(serde_json::from_value::<crate::widgets::Incoming>(w).is_ok());
    }

    #[test]
    fn finished_runs_answer_and_failures_say_why() {
        let h = hermes();
        h.board.lock().unwrap().jobs.push(Job {
            run: "r".into(),
            title: "Camera voice control".into(),
            request: None,
            started_ms: 0,
            done_ms: None,
            outcome: None,
        });
        assert!(h.finished("r", &json!({"status":"running"})).is_none());
        assert_eq!(h.finished("r", &json!({"status":"completed", "output":" Filed it as issue 12.\nWidget title: Filed camera control issue "})), Some(Ok("Filed it as issue 12.".into())));
        assert_eq!(
            h.board.lock().unwrap().jobs[0].outcome,
            Some(Outcome::Completed(Some("Filed camera control issue".into())))
        );
        assert_eq!(
            h.finished("r", &json!({"status":"failed","error":"model down"})),
            Some(Err("couldn't finish it: model down".into()))
        );
    }

    #[tokio::test]
    async fn restart_restores_outcomes_and_resumes_the_original_run() {
        let path = std::env::temp_dir().join(format!("glass-hermes-history-{}-{}.json", std::process::id(), now_ms()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = Config { url: format!("http://{}", listener.local_addr().unwrap()), ..Config::default() };
        let api = axum::Router::new().route(
            "/v1/runs/pending",
            axum::routing::get(|| async {
                axum::Json(
                    json!({"status":"completed","output":"It's fixed.\nWidget title: Improved camera voice control"}),
                )
            }),
        );
        let server = tokio::spawn(async move {
            axum::serve(listener, api).await.unwrap();
        });
        let replies = Replies::new(None);
        let open = || Hermes::new(cfg.clone(), replies.clone(), Some(path.clone()));
        let h = open();
        let now = now_ms();
        for (run, title, done_ms) in
            [("pending", "Camera voice control", None), ("finished", "Updated forecast", Some(now))]
        {
            h.add_job(Job {
                run: run.into(),
                title: title.into(),
                request: done_ms.is_none().then(|| "Fix the camera please".into()),
                started_ms: now - 180_000,
                done_ms,
                outcome: done_ms.map(|_| Outcome::Completed(None)),
            });
        }
        drop(h);

        let restored = open();
        let mut pending = restored.unfinished();
        assert_eq!(pending.len(), 1);
        assert_eq!(restored.widget(now)["items"][0]["value"], "Working · 3m");
        assert_eq!(restored.widget(now)["items"][1]["value"], "Done · 3m");
        restored.clone().follow(pending.pop().unwrap()).await;
        let reply = replies.take().unwrap();
        assert_eq!(
            (reply.id.as_str(), reply.request.as_str(), reply.text.as_str()),
            ("pending", "Fix the camera please", "It's fixed.")
        );
        assert!(replies.take().is_none());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("Fix the camera please"));

        let restarted_again = open();
        assert!(restarted_again.unfinished().is_empty());
        assert!(
            restarted_again.widget(now_ms())["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["text"] == "Improved camera voice control")
        );
        assert_eq!(restarted_again.widget(now_ms() + SHOW_DONE_MS)["items"][0]["text"], "No recent activity");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]");
        server.abort();
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn without_a_url_or_key_she_says_hermes_isnt_set_up() {
        assert!(hermes().delegate("anything", Mode::Ask, None).await.starts_with("error: Hermes isn't set up"));
    }
}
