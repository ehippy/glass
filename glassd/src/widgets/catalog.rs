//! Widget identity belongs to the catalog. A sender's label, headline and title belong to its reading.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub category: &'static str,
    pub provider: String,
    pub description: &'static str,
    pub aliases: Vec<String>,
    /// Built-in availability depends on display state. Sender availability is known here.
    pub available: Option<bool>,
}

type Definition = (&'static str, &'static str, &'static str, &'static str, &'static [&'static str]);

const BUILTINS: &[Definition] = &[
    ("local/agenda", "Agenda", "Day & Weather", "Upcoming events from your calendar.", &["calendar"]),
    (
        "local/weather",
        "Current Weather",
        "Day & Weather",
        "Current temperature and conditions.",
        &["weather", "today's weather", "todays weather"],
    ),
    (
        "local/forecast",
        "7-Day Forecast",
        "Day & Weather",
        "Daily highs and conditions for the week ahead.",
        &["forecast", "the week", "seven day forecast", "seven-day forecast", "7 day forecast"],
    ),
    ("local/notes", "Notes", "Reminders", "Messages and reminders you leave on the mirror.", &[]),
    ("local/timer", "Timers", "Reminders", "Time remaining on your running timers.", &["timer"]),
    ("local/video", "Video", "Media", "The video currently playing on Glass.", &["the video"]),
    ("local/network", "Network", "System", "Connection problems as they happen.", &[]),
];

const SENDERS: &[Definition] = &[
    ("sender/demo/indoor", "Indoor Temperature", "Home", "The current temperature indoors.", &["inside temperature"]),
    ("sender/eats/tonight", "Tonight’s Dinner", "Home", "Dinner on the household meal plan.", &["tonight's dinner"]),
    (
        "sender/hermes/week-dinners",
        "Dinner Plan",
        "Home",
        "Dinners planned for the week.",
        &["week dinners", "dinners"],
    ),
    (
        "sender/mirror/christmas-days",
        "Christmas Countdown",
        "Reminders",
        "Time until Christmas Day.",
        &["christmas", "christmas days"],
    ),
    ("sender/things/today", "To-Dos", "Reminders", "Today’s tasks from Things.", &["today's tasks"]),
    ("sender/hermes/gamer-backlog", "Game Backlog", "Media", "Games you want to play.", &["gamer backlog", "backlog"]),
    ("sender/news/headlines", "Headlines", "Media", "The latest story from your news feeds.", &["news"]),
    ("sender/pulse/playing", "Recently Played", "Media", "Games you’ve been playing lately.", &[]),
    ("sender/sonos/now", "Now Playing", "Media", "Music currently playing.", &["music", "sonos"]),
    ("sender/glass/debug", "Mirror Debug", "System", "Renderer and gesture diagnostics.", &["debug", "debug widget"]),
    ("sender/glass/health", "Mirror Health", "System", "Performance and health of the mirror.", &["glass health"]),
    ("sender/glass/hermes", "Hermes Activity", "System", "Recent Hermes work and its status.", &["hermes"]),
    ("sender/hermes/rack-b", "Rack B", "System", "Status readings for Rack B.", &[]),
    ("sender/hermes/recent-work", "Recent Work", "System", "Recent work reported by Hermes.", &[]),
    ("sender/prometheus/ai", "AI Server", "System", "Metrics for the AI server.", &[]),
    ("sender/prometheus/batteries", "Batteries", "System", "Battery readings from your devices.", &[]),
    ("sender/prometheus/temps", "Device Temperatures", "System", "Temperature readings for your devices.", &["temps"]),
    ("sender/pulse/fleet", "Fleet Status", "System", "Hosts that need attention.", &["fleet"]),
    ("sender/pulse/thrust", "Repository Activity", "System", "Repositories with recent activity.", &["thrust"]),
    (
        "sender/vision/sees",
        "Camera Activity",
        "System",
        "The latest observation from the mirror camera.",
        &["camera sees"],
    ),
];

fn humanize(value: &str) -> String {
    value
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn entries(live: BTreeSet<String>, referenced: impl IntoIterator<Item = String>) -> Vec<Entry> {
    let registered: BTreeMap<_, _> =
        crate::plugin::registry().widget_names().into_iter().map(|widget| (widget.id.clone(), widget)).collect();
    let ids: BTreeSet<_> = BUILTINS
        .iter()
        .map(|definition| definition.0.to_string())
        .chain(registered.keys().cloned())
        .chain(live.iter().cloned())
        .chain(referenced)
        .collect();
    let mut entries: Vec<_> = ids
        .into_iter()
        .filter(|id| id != "sender/axon/activity" && id != "local/agents")
        .map(|id| {
            let definition = BUILTINS.iter().chain(SENDERS).find(|definition| definition.0 == id);
            let plugin = registered.get(&id);
            let mut aliases: Vec<_> =
                definition.into_iter().flat_map(|d| d.4.iter().map(|alias| alias.to_string())).collect();
            if let Some(plugin) = plugin {
                aliases.extend(plugin.aliases.iter().cloned());
                aliases.push(plugin.spoken.clone());
            }
            aliases.sort();
            aliases.dedup();
            let source = id.split('/').nth(1).unwrap_or_default();
            let key = id.rsplit('/').next().unwrap_or_default();
            let builtin = id.starts_with("local/");
            let provider = if builtin { "Glass".into() } else { humanize(source) };
            let name = definition
                .map(|d| d.1.to_string())
                .or_else(|| plugin.map(|p| humanize(&p.spoken)))
                .unwrap_or_else(|| humanize(key));
            Entry {
                available: (!builtin).then(|| live.contains(&id)),
                category: definition.map_or("Other", |d| d.2),
                description: definition.map_or("", |d| d.3),
                id,
                name,
                provider,
                aliases,
            }
        })
        .collect();
    const CATEGORIES: &[&str] = &["Day & Weather", "Reminders", "Home", "Media", "System", "Other"];
    entries.sort_by(|a, b| {
        let order = |category| CATEGORIES.iter().position(|entry| *entry == category);
        order(a.category).cmp(&order(b.category)).then_with(|| a.name.cmp(&b.name)).then_with(|| a.id.cmp(&b.id))
    });
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_referenced_widgets_keep_their_names_without_live_data() {
        let live = BTreeSet::from(["sender/sonos/now".into(), "sender/axon/activity".into()]);
        let saved =
            vec!["sender/sonos/now".into(), "sender/mirror/christmas-days".into(), "sender/my-house/front_door".into()];
        let available = entries(live, saved.clone());
        let quiet = entries(BTreeSet::new(), saved);
        for (id, name, category) in [
            ("sender/sonos/now", "Now Playing", "Media"),
            ("sender/mirror/christmas-days", "Christmas Countdown", "Reminders"),
            ("sender/my-house/front_door", "Front Door", "Other"),
        ] {
            for catalog in [&available, &quiet] {
                let entry = catalog.iter().find(|entry| entry.id == id).unwrap();
                assert_eq!(entry.name, name);
                assert_eq!(entry.category, category);
            }
        }
        assert_eq!(available.iter().find(|e| e.id == "sender/sonos/now").unwrap().available, Some(true));
        assert_eq!(quiet.iter().find(|e| e.id == "sender/sonos/now").unwrap().available, Some(false));
        assert!(available.iter().all(|entry| entry.id != "sender/axon/activity"));
    }
}
