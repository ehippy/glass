//! Things 3's Today list on the mirror, through things.http (a small HTTP wrapper around Things on
//! a Mac, github.com/ehippy/things.http). Polled into a list widget while there's anything to do,
//! and read, added to and checked off by voice. The service wants HTTP Basic auth: `user:password`
//! on the first line of [things] credentials_file, which stays out of git.

use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config;
use crate::widgets::Widgets;

const SOURCE: &str = "things";
const ID: &str = "today";
/// The widget's id, for configure_widget.
pub const WIDGET: &str = "sender/things/today";

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Todo {
    pub uuid: String,
    pub title: String,
    #[serde(default)]
    pub deadline: Option<String>,
}

/// The service, for the poller and the voice tool. Unset (no url, or no credentials yet): the
/// tool says so.
#[derive(Clone, Default)]
pub struct Things {
    cfg: Option<config::Things>,
}

impl Things {
    pub fn new(cfg: &config::Things) -> Self {
        Self { cfg: (!cfg.url.is_empty()).then(|| cfg.clone()) }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> anyhow::Result<reqwest::RequestBuilder> {
        let cfg = self.cfg.as_ref().context("Things isn't set up ([things] url)")?;
        let text = std::fs::read_to_string(&cfg.credentials_file)
            .with_context(|| format!("no Things credentials in {}", cfg.credentials_file.display()))?;
        let (user, password) = text
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .split_once(':')
            .with_context(|| format!("{} should hold user:password", cfg.credentials_file.display()))?;
        Ok(client()
            .request(method, format!("{}{path}", cfg.url.trim_end_matches('/')))
            .basic_auth(user, Some(password)))
    }

    /// Today's to-dos, fresh from Things.
    pub async fn fetch(&self) -> anyhow::Result<Vec<Todo>> {
        let response = self.request(reqwest::Method::GET, "/today")?.send().await.context("reaching things.http")?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            anyhow::bail!("things.http turned down the credentials");
        }
        Ok(open_todos(response.error_for_status()?.json().await?))
    }

    /// What the voice tool does: `list` (read Today), `add` (a to-do for today), or `done` (check
    /// off the one whose title best matches `text`).
    pub async fn act(&self, action: &str, text: Option<&str>) -> String {
        let text = text.map(str::trim).filter(|t| !t.is_empty());
        let result = match (action, text) {
            ("list", _) => self.fetch().await.map(|todos| spoken(&todos)),
            ("add", Some(title)) => self.add(title).await.map(|_| format!("Added {title} to today.")),
            ("done", Some(what)) => self.done(what).await,
            ("add" | "done", None) => return "error: add and done need the to-do's text".into(),
            _ => return "error: action must be list, add or done".into(),
        };
        result.unwrap_or_else(|e| format!("error: {e:#}"))
    }

    /// Shows up on the widget at the next poll: Things takes a moment to write it.
    async fn add(&self, title: &str) -> anyhow::Result<()> {
        writable(
            self.request(reqwest::Method::POST, "/tasks")?
                .json(&json!({"title": title, "when": "today"}))
                .send()
                .await?,
        )
    }

    async fn done(&self, what: &str) -> anyhow::Result<String> {
        let todos = self.fetch().await?;
        let Some(todo) = best_match(&todos, what) else {
            anyhow::bail!("nothing on today's list sounds like {what:?}");
        };
        let response = self.request(reqwest::Method::POST, &format!("/tasks/{}/complete", todo.uuid))?.send().await?;
        writable(response)?;
        Ok(format!("Checked off {}.", todo.title))
    }
}

/// The Today list holds to-dos, and projects scheduled for today: those aren't checked off here.
fn open_todos(items: Vec<Value>) -> Vec<Todo> {
    items
        .into_iter()
        .filter(|i| i["type"] == "to-do" && i["status"] == "incomplete")
        .filter_map(|i| serde_json::from_value(i).ok())
        .collect()
}

/// Writes go through Things.app itself, which needs someone logged in on that Mac.
fn writable(response: reqwest::Response) -> anyhow::Result<()> {
    match response.status() {
        s if s.is_success() => Ok(()),
        reqwest::StatusCode::SERVICE_UNAVAILABLE => {
            anyhow::bail!("Things can't take changes right now (nobody's logged in on that Mac)")
        }
        s => anyhow::bail!("things.http said {s}"),
    }
}

fn spoken(todos: &[Todo]) -> String {
    match todos {
        [] => "Nothing left on today's list.".into(),
        [one] => format!("Just one thing today: {}.", one.title),
        _ => {
            let names: Vec<&str> = todos.iter().take(5).map(|t| t.title.as_str()).collect();
            let more = todos.len().saturating_sub(5);
            let (last, rest) = names.split_last().unwrap();
            format!(
                "{} things today: {}, and {last}{}.",
                todos.len(),
                rest.join(", "),
                if more > 0 { format!(", plus {more} more") } else { String::new() }
            )
        }
    }
}

/// The to-do whose title shares the most words with what was said (at least one).
fn best_match<'a>(todos: &'a [Todo], said: &str) -> Option<&'a Todo> {
    let words = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 2)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let want = words(said);
    todos
        .iter()
        .map(|t| (words(&t.title).iter().filter(|w| want.contains(w)).count(), t))
        .filter(|(n, _)| *n > 0)
        .max_by_key(|(n, _)| *n)
        .map(|(_, t)| t)
}

/// The widget: the first five, with a due date where there is one.
fn widget(todos: &[Todo], today: &str) -> Value {
    let items: Vec<Value> = todos.iter().take(5).map(|t| {
        let due = t.deadline.as_deref().map(|d| if d <= today { "due".to_string() } else { short_date(d) });
        json!({"text": t.title, "value": due, "state": if due.as_deref() == Some("due") { Some("warn") } else { None }})
    }).collect();
    // your own list for today leads the quiet widgets, and anything due asks for the activity tier
    let due = items.iter().any(|i| i["value"] == "due");
    json!({"kind": "list", "label": format!("Today · {}", todos.len()), "items": items, "icon": "check2-square", "size": "medium",
           "priority": 5, "tier": if due { "activity" } else { "ambient" }})
}

/// "2026-10-30" -> "Oct 30".
fn short_date(d: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = d.split('-').skip(1).map(|p| p.parse::<usize>().unwrap_or(0));
    match (parts.next(), parts.next()) {
        (Some(m @ 1..=12), Some(day)) => format!("{} {day}", MONTHS[m - 1]),
        _ => d.to_string(),
    }
}

/// Keeps the widget current while there's anything on Today.
pub async fn run(cfg: config::Things, things: Things, widgets: Widgets) {
    if cfg.url.is_empty() {
        return;
    }
    let every = Duration::from_secs(cfg.poll_seconds.max(15));
    let mut complaint = String::new();
    let mut first = true;
    loop {
        match things.fetch().await {
            Ok(todos) if todos.is_empty() => {
                widgets.delete(SOURCE, ID);
            }
            Ok(todos) => {
                let mut w = widget(&todos, &crate::clock::local("%Y-%m-%d"));
                w["ttl"] = (every.as_secs() * 4).max(120).into();
                if let Err(e) =
                    serde_json::from_value(w).map_err(|e| e.to_string()).and_then(|n| widgets.put(SOURCE, ID, n))
                {
                    tracing::warn!("things widget: {e}");
                }
                complaint.clear();
            }
            Err(e) => {
                // said once, and not on the first poll, which often can't reach the network yet
                let said = format!("{e:#}");
                if said != complaint && !first {
                    tracing::warn!("things: {said}");
                }
                complaint = said;
            }
        }
        first = false;
        tokio::time::sleep(every).await;
    }
}

fn client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(8)).build().expect("an http client"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(title: &str, deadline: Option<&str>) -> Todo {
        Todo { uuid: title.to_lowercase().replace(' ', "-"), title: title.into(), deadline: deadline.map(String::from) }
    }

    #[test]
    fn reads_out_and_draws_today() {
        let todos = vec![
            todo("Call the vet", Some("2026-10-24")),
            todo("Pay water bill", Some("2026-10-30")),
            todo("Fix the gate", None),
        ];
        assert_eq!(spoken(&todos), "3 things today: Call the vet, Pay water bill, and Fix the gate.");
        assert_eq!(spoken(&todos[..1]), "Just one thing today: Call the vet.");
        assert_eq!(spoken(&[]), "Nothing left on today's list.");
        let w = widget(&todos, "2026-10-24");
        assert_eq!(w["label"], "Today · 3");
        assert_eq!(w["items"][0]["value"], "due");
        assert_eq!(w["items"][0]["state"], "warn");
        assert_eq!(w["items"][1]["value"], "Oct 30");
        assert!(w["items"][2]["value"].is_null());
        let incoming: crate::widgets::Incoming = serde_json::from_value(w).unwrap();
        assert!(matches!(incoming.content, crate::widgets::Content::List { .. }));
    }

    #[test]
    fn done_finds_the_closest_title() {
        let todos = vec![todo("Call the vet", None), todo("Pay water bill", None)];
        assert_eq!(best_match(&todos, "I paid the water bill").unwrap().title, "Pay water bill");
        assert_eq!(best_match(&todos, "the vet").unwrap().title, "Call the vet");
        assert!(best_match(&todos, "groceries").is_none());
    }

    #[test]
    fn the_today_list_keeps_only_open_todos() {
        let raw = json!([
            {"uuid": "a", "type": "to-do", "status": "incomplete", "title": "Call the vet", "deadline": null},
            {"uuid": "b", "type": "project", "status": "incomplete", "title": "Garage"},
            {"uuid": "c", "type": "to-do", "status": "completed", "title": "Done already"},
        ]);
        let todos = open_todos(raw.as_array().unwrap().clone());
        assert_eq!(todos.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Call the vet"]);
    }
}
