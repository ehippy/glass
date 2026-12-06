//! The debug widget, `sender/glass/debug`: what she heard, each tool call as it starts and as it
//! comes back, and what she said, updated live while a turn runs and kept for the last few turns.
//! It took reading the Pi's turn log to see she'd opened the now-playing view while the music
//! widget was still hidden (2026-12-04); this puts the same on the glass. Hidden until he asks
//! ("show the debug widget"); the turn log (turnlog.rs) keeps the full record after the fact.
//! Camera descriptions and anything that looks like a secret never reach it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

pub const ID: &str = "sender/glass/debug";
const SOURCE: &str = "glass";
const NAME: &str = "debug";
/// Turns kept; the widget shows as many rows of them as fit (12 full screen, 5 on the shelf).
const TURNS: usize = 4;
const ROWS: usize = 12;

struct Call {
    name: String,
    args: String,
    result: Option<String>,
    started: Instant,
    ms: u64,
}

struct Turn {
    n: u64,
    heard: String,
    at: String,
    started: Instant,
    calls: Vec<Call>,
    /// What she said (or why she didn't), its mark, and how long the turn took.
    end: Option<(String, Option<&'static str>, u64)>,
}

#[derive(Default)]
struct State {
    turns: VecDeque<Turn>,
    next: u64,
}

/// A started tool call, to match its result to its row.
pub struct Started {
    turn: u64,
    index: usize,
}

#[derive(Clone)]
pub struct Feed {
    widgets: crate::widgets::Widgets,
    state: Arc<Mutex<State>>,
}

impl Feed {
    pub fn new(widgets: crate::widgets::Widgets) -> Self {
        widgets.hide_by_default(ID);
        let feed = Self { widgets, state: Arc::default() };
        feed.publish();
        feed
    }

    /// A turn begins with what was heard. One still open (no reply was logged) closes as it is.
    pub fn heard(&self, text: &str) {
        let mut s = self.state.lock().unwrap();
        for t in s.turns.iter_mut().filter(|t| t.end.is_none()) {
            t.end = Some(("(no reply)".into(), None, t.started.elapsed().as_millis() as u64));
        }
        s.next += 1;
        let n = s.next;
        s.turns.push_front(Turn {
            n,
            heard: clip(text, 140),
            at: crate::clock::local("%H:%M:%S"),
            started: Instant::now(),
            calls: Vec::new(),
            end: None,
        });
        s.turns.truncate(TURNS);
        drop(s);
        self.publish();
    }

    /// A tool call starting: its row shows running until `tool_done`.
    pub fn tool_started(&self, name: &str, arguments: &str) -> Started {
        let mut s = self.state.lock().unwrap();
        if s.turns.front().is_none_or(|t| t.end.is_some()) {
            // something called a tool outside a heard turn (a button press logs its own heard)
            drop(s);
            self.heard("(no words)");
            s = self.state.lock().unwrap();
        }
        let turn = s.turns.front_mut().unwrap();
        turn.calls.push(Call {
            name: name.into(),
            args: short_args(arguments),
            result: None,
            started: Instant::now(),
            ms: 0,
        });
        let started = Started { turn: turn.n, index: turn.calls.len() - 1 };
        drop(s);
        self.publish();
        started
    }

    pub fn tool_done(&self, started: Started, result: &str) {
        let mut s = self.state.lock().unwrap();
        let Some(call) = s.turns.iter_mut().find(|t| t.n == started.turn).and_then(|t| t.calls.get_mut(started.index))
        else {
            return;
        };
        call.ms = call.started.elapsed().as_millis() as u64;
        call.result = Some(short_result(&call.name, result));
        drop(s);
        self.publish();
    }

    /// The turn's end, from the record the turn log gets: her reply, or why there wasn't one.
    /// Tool calls made outside `Tools::run` (a message straight to Hermes) come from it too.
    pub fn finish(&self, record: &Value) {
        let mut s = self.state.lock().unwrap();
        let Some(turn) = s.turns.front_mut().filter(|t| t.end.is_none()) else { return };
        if turn.calls.is_empty() {
            for call in record["tools"].as_array().into_iter().flatten() {
                let name = call["name"].as_str().unwrap_or("?").to_string();
                let args = match &call["args"] {
                    Value::String(a) => short_args(a),
                    other => short_args(&other.to_string()),
                };
                let result = short_result(&name, call["result"].as_str().unwrap_or_default());
                turn.calls.push(Call { name, args, result: Some(result), started: Instant::now(), ms: 0 });
            }
        }
        let reply = record["reply"].as_str().unwrap_or_default();
        let (text, mark) = if let Some(error) = record["error"].as_str() {
            (format!("failed: {error}"), Some("error"))
        } else if record["path"] == "not for me" {
            ("(not for her: no reply)".into(), None)
        } else if record["interrupted"] == true {
            (format!("cut off: {reply}"), Some("warn"))
        } else if record["unacted_command"] == true {
            (format!("said, without acting: {reply}"), Some("warn"))
        } else if reply.is_empty() {
            ("(chirp, no words)".into(), None)
        } else {
            (format!("said: {reply}"), None)
        };
        let ms = record["ms"].as_u64().unwrap_or_else(|| turn.started.elapsed().as_millis() as u64);
        turn.end = Some((clip(&text, 160), mark, ms));
        drop(s);
        self.publish();
    }

    /// Newest turn first; each turn's rows in the order they happened.
    fn rows(&self) -> Vec<Value> {
        let s = self.state.lock().unwrap();
        let mut rows = Vec::new();
        for t in &s.turns {
            let mut heard = json!({"text": format!("heard: {}", t.heard), "value": t.at});
            if t.end.is_none() {
                heard["state"] = "running".into();
            }
            rows.push(heard);
            for c in &t.calls {
                rows.push(match &c.result {
                    None => json!({"text": format!("{} {}", c.name, c.args).trim_end(), "state": "running"}),
                    Some(r) => json!({
                        "text": format!("{} {} → {r}", c.name, c.args).replace("  ", " "),
                        "value": seconds(c.ms),
                        "state": if crate::agent::action_failed(r) { "error" } else { "ok" },
                    }),
                });
            }
            if let Some((text, mark, ms)) = &t.end {
                let mut row = json!({"text": text, "value": seconds(*ms)});
                if let Some(mark) = mark {
                    row["state"] = (*mark).into();
                }
                rows.push(row);
            }
        }
        rows.truncate(ROWS);
        if rows.is_empty() {
            rows.push(json!({"text": "nothing heard yet"}));
        }
        rows
    }

    fn publish(&self) {
        let widget = json!({
            "kind": "list", "label": "Debug", "items": self.rows(), "dense": true,
            "size": "wide", "priority": 10, "icon": "bug", "ttl": 604800,
        });
        if let Err(e) = serde_json::from_value(widget)
            .map_err(|e| e.to_string())
            .and_then(|w| self.widgets.put_live(SOURCE, NAME, w))
        {
            tracing::warn!("debug widget: {e}");
        }
    }
}

fn seconds(ms: u64) -> String {
    format!("{:.1}s", ms as f64 / 1000.0)
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n { format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end()) } else { s }
}

/// A key whose value is nobody's business on a mirror.
fn secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["token", "secret", "password", "passwd", "api_key", "apikey", "auth", "cookie", "credential"]
        .iter()
        .any(|s| key.contains(s))
}

/// `target=music action=show`: each argument's value, short, secrets blanked.
fn short_args(arguments: &str) -> String {
    match serde_json::from_str::<Value>(arguments) {
        Ok(Value::Object(m)) => m
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    _ if secret(k) => "•••".to_string(),
                    Value::String(s) => clip(s, 40),
                    other => clip(&other.to_string(), 40),
                };
                format!("{k}={v}")
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => clip(arguments, 40),
    }
}

fn short_result(tool: &str, result: &str) -> String {
    if tool == "describe_camera" && !result.starts_with("error") {
        return "(camera description not shown)".into();
    }
    if result.trim().is_empty() {
        return "(nothing)".into();
    }
    clip(result, 110)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed() -> (Feed, crate::widgets::Widgets) {
        let path = std::env::temp_dir().join(format!(
            "glass-debugfeed-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let widgets = crate::widgets::Widgets::new(crate::hub::Hub::new(), path);
        (Feed::new(widgets.clone()), widgets)
    }

    /// The rows as the page gets them, from the widget store.
    fn shown(widgets: &crate::widgets::Widgets) -> Vec<Value> {
        let w = widgets.all().into_iter().find(|w| w.source == "glass" && w.id == "debug").unwrap();
        serde_json::to_value(&w.content).unwrap()["items"].as_array().unwrap().clone()
    }

    #[test]
    fn hidden_until_asked_and_resolves_by_name() {
        let (_feed, widgets) = feed();
        assert!(widgets.preferences()[ID].hidden);
        let w = widgets.all().into_iter().find(|w| w.id == "debug").unwrap();
        assert_eq!(serde_json::to_value(&w.content).unwrap()["dense"], true, "small type, more rows");
        assert_eq!(widgets.resolve("the debug widget").unwrap(), ID);
        widgets.configure("debug", "show", None, None, None).unwrap();
        assert!(!widgets.preferences()[ID].hidden);
        // his choice stands: a restart doesn't hide it again
        widgets.hide_by_default(ID);
        assert!(!widgets.preferences()[ID].hidden);
    }

    #[test]
    fn each_step_shows_while_the_turn_runs() {
        let (feed, widgets) = feed();
        feed.heard("show the music art");
        let rows = shown(&widgets);
        assert_eq!(rows[0]["text"], "heard: show the music art");
        assert_eq!(rows[0]["state"], "running");

        // a call shows as it starts, before it returns
        let call = feed.tool_started("configure_widget", r#"{"target":"music","action":"show"}"#);
        let rows = shown(&widgets);
        assert_eq!(rows[1]["text"], "configure_widget action=show target=music");
        assert_eq!(rows[1]["state"], "running");

        feed.tool_done(call, "Enabled the music widget. It will stay enabled when it has data.");
        let rows = shown(&widgets);
        assert!(rows[1]["text"].as_str().unwrap().contains("→ Enabled the music widget"), "{rows:?}");
        assert_eq!(rows[1]["state"], "ok");
        let failed = feed.tool_started("now_playing", "{}");
        feed.tool_done(failed, "error: nothing playing");
        assert_eq!(shown(&widgets)[2]["state"], "error");

        feed.finish(&json!({"path": "agent", "reply": "Here's the art.", "ms": 2300}));
        let rows = shown(&widgets);
        assert!(rows[0].get("state").is_none(), "the turn is over: {rows:?}");
        assert_eq!(rows[3]["text"], "said: Here's the art.");
        assert_eq!(rows[3]["value"], "2.3s");

        // the next turn goes on top, the last one stays under it
        feed.heard("what time is it");
        let rows = shown(&widgets);
        assert_eq!(rows[0]["text"], "heard: what time is it");
        assert_eq!(rows[1]["text"], "heard: show the music art");
    }

    #[test]
    fn keeps_the_camera_and_secrets_off_the_glass() {
        let (feed, widgets) = feed();
        feed.heard("what do you see");
        let call = feed.tool_started("describe_camera", r#"{"detail":"brief"}"#);
        feed.tool_done(call, "A man in a blue shirt stands in a kitchen.");
        let call = feed.tool_started("web", r#"{"url":"http://x","api_token":"hunter2"}"#);
        feed.tool_done(call, "ok");
        let text =
            shown(&widgets).iter().map(|r| r["text"].as_str().unwrap().to_string()).collect::<Vec<_>>().join("\n");
        assert!(!text.contains("blue shirt") && text.contains("camera description not shown"), "{text}");
        assert!(!text.contains("hunter2") && text.contains("api_token=•••"), "{text}");
    }

    #[test]
    fn a_relayed_turn_shows_its_calls_from_the_record() {
        let (feed, widgets) = feed();
        feed.heard("tell hermes hi");
        feed.finish(&json!({"path": "relay", "reply": "", "tools": [
            {"name": "hermes", "args": {"action": "ask", "text": "hi"}, "result": "sent"}]}));
        let rows = shown(&widgets);
        assert_eq!(rows[1]["text"], "hermes action=ask text=hi → sent");
        assert_eq!(rows[2]["text"], "(chirp, no words)");
    }

    #[test]
    fn rows_stop_at_twelve() {
        let (feed, widgets) = feed();
        for i in 0..6 {
            feed.heard(&format!("turn {i}"));
            for _ in 0..3 {
                let c = feed.tool_started("get_screen", "{}");
                feed.tool_done(c, "ok");
            }
            feed.finish(&json!({"reply": "done"}));
        }
        let rows = shown(&widgets);
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[0]["text"], "heard: turn 5");
    }
}
