//! Quiet, data-only readouts from external senders. Every kind is data the display draws in its
//! own style; nothing a sender sends is markup or code. See WIDGETS.md.
mod catalog;

pub use crate::config::WidgetRotation;
use crate::hub::Hub;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

const MAX_WIDGET_TTL_SECONDS: u64 = 7 * 86_400;
pub const MAX_COUNTDOWN_SECONDS: u64 = 366 * 86_400;
pub const COUNTDOWN_GRACE_SECONDS: u64 = 60;

const SLOTS: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

/// A widget's id as she'd say it: "sender/hermes/week-dinners" is "week dinners".
pub fn name_of(id: &str) -> String {
    match crate::plugin::registry().widget_name(id) {
        Some(w) => w.spoken,
        None => id.rsplit('/').next().unwrap_or(id).replace(['-', '_'], " "),
    }
}

pub use crate::clock::now_ms;
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Stat {
        value: String,
        label: String,
        /// A picture beside it: only one of glassd's own (/art/..., from art.rs).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        art: Option<String>,
    },
    Countdown {
        ends_ms: u64,
        label: String,
    },
    /// Up to twelve rows, each with an optional kicker over its words, a short value and a status
    /// mark, and a row's own history or picture beside it.
    List {
        label: String,
        items: Vec<ListItem>,
        /// Small type, rows wrapped, as many as fit (the debug widget): more words, less size.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dense: bool,
        /// A caps line under the label: the window the numbers cover, or how old they are
        /// ("last 7 days", "as of 4m ago"). A read of a feed says how fresh it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// How a row's history is drawn: a line (default) or bars, which is how a volume reads.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<Chart>,
    },
    /// Up to five rows, each done or not.
    Checklist {
        label: String,
        items: Vec<CheckItem>,
    },
    /// 0 to 100, with an optional detail ("12 min left").
    Progress {
        label: String,
        percent: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// 2 to 48 numbers, oldest first; the last is the current value.
    Trend {
        label: String,
        points: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// A caps line under the label: the window, or how old the reading is ("last 3 hours").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// A line (default) or bars. Bars is for amounts over equal spans, where a flat week of
        /// nothing reads as zero work rather than as rest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<Chart>,
    },
    /// A value within a range (default 0 to 100).
    Meter {
        label: String,
        value: f64,
        #[serde(default)]
        min: f64,
        #[serde(default = "hundred")]
        max: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    NowPlaying {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artist: Option<String>,
        #[serde(default = "now_playing")]
        label: String,
        /// The cover. Only glassd's own Sonos copy: senders can't point the page at other hosts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        art: Option<String>,
    },
    /// Up to four ring gauges side by side, each 0 to 100 full, with its reading, a label and
    /// recent history (a sparkline under it). The glass's own health uses it.
    Gauges {
        label: String,
        gauges: Vec<Gauge>,
        /// A line in the caption ("load 0.42 · up 3 d").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// One news story across the shelf: its picture, headline, subheadline, and where and when
    /// it's from (label: the source; detail: "2 h ago").
    Story {
        headline: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// The cover: only glassd's own copy (/art/...).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        art: Option<String>,
    },
    /// Pictures the sender uploaded (`@name`, see uploads.rs), one at a time, each for `seconds`:
    /// a photo frame on the shelf, the picture alone in a corner.
    Gallery {
        label: String,
        pictures: Vec<Slide>,
        #[serde(default = "slide_seconds")]
        seconds: u32,
    },
}
fn slide_seconds() -> u32 {
    20
}
/// One of a gallery's pictures, with an optional line under it ("Lake Dillon, 2019").
#[derive(Clone, Serialize, Deserialize)]
pub struct Slide {
    pub art: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}
fn hundred() -> f64 {
    100.0
}
fn now_playing() -> String {
    "Now playing".into()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ListItem {
    pub text: String,
    /// A caps line over the row's words: who a row belongs to ("claude · axon"), so its words get
    /// the line to themselves. It is a field, not a prefix, because a row split on a dot reads as
    /// one long thought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kicker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// A caps line under the value: what the number counts, or the second one
    /// ("64 pics · 41 s", "+408 −77").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    /// A status mark beside the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Mark>,
    /// Whose row it is, in the agent's own word ("claude", "hermes"): the page draws the row's mark
    /// in that agent's colour, so a board of mixed agents reads before it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Recent history, oldest first: a small sparkline in the row (on the shelf and full screen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<f64>>,
    /// A thumbnail for the row, full screen: only one of glassd's own (/art/...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Gauge {
    pub label: String,
    /// How full the ring is, 0 to 100.
    pub value: f64,
    /// The reading shown inside it ("62°C", "34 GiB").
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<f64>>,
    /// warn or error tints it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Mark>,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Ok,
    Running,
    Warn,
    Error,
    Idle,
}
/// How a series of numbers is drawn. `bars` is for volume: a bar of nothing says none, a point of
/// nothing says the line ended.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chart {
    Line,
    Bars,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct CheckItem {
    pub text: String,
    pub ok: bool,
}
/// How much room a widget asks for: a corner (small), half the shelf (medium), all of the shelf
/// (wide), or the center (large): the double-height place over the shelf where the clock rests,
/// which only he gives (a sender's large is the whole shelf).
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    Small,
    Medium,
    Wide,
    Large,
}

/// Where he can put a widget: the four corners, the left and right halves of the shelf, the whole
/// shelf, and the center (as the page names them).
pub const PLACES: [&str; 8] =
    ["top-left", "top-right", "bottom-left", "bottom-right", "shelf-left", "shelf-right", "shelf", "center"];
/// External senders can request these two tiers. Attention is reserved for local policy.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Ambient,
    Activity,
}
#[derive(Deserialize)]
pub struct Incoming {
    #[serde(flatten)]
    pub content: Content,
    pub ttl: Option<u64>,
    pub expires_ms: Option<u64>,
    #[serde(default)]
    pub priority: u8,
    pub tier: Option<Tier>,
    pub size: Option<Size>,
    /// A Bootstrap Icons name, drawn beside the widget (see icons.rs).
    pub icon: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Widget {
    pub source: String,
    pub id: String,
    #[serde(flatten)]
    pub content: Content,
    pub expires_ms: u64,
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<Tier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Preference {
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub hidden: bool,
    pub tier: Option<Tier>,
    #[serde(default)]
    pub slot: Option<String>,
    /// The household's choice of size, over the widget's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// When he last asked for it to be shown or sized: the newest ask gets the room first when
    /// pinned widgets don't all fit (the page halves an older large one rather than drop the new).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
}
#[derive(Clone)]
pub struct Widgets {
    pub center: crate::center::Center,
    inner: Arc<Mutex<BTreeMap<String, Widget>>>,
    published_catalog: Arc<Mutex<Vec<catalog::Entry>>>,
    path: PathBuf,
    hub: Hub,
    preferences: Arc<Mutex<BTreeMap<String, Preference>>>,
    /// Corners he asked to share ("rotate the dinners and the Christmas countdown in the top
    /// left"), saved; over glassd.toml's `widget_rotations` for the same corner. An empty one
    /// stops the configured rotation there.
    rotations: Arc<Mutex<Vec<WidgetRotation>>>,
    configured: Arc<Mutex<Vec<WidgetRotation>>>,
    /// The backlog titles seen so far, saved (`widgets.backlog-cache.json`): the backlog sender
    /// refreshes slowly and its widget expires, but his spoken game names must keep resolving.
    backlog_cache: Arc<Mutex<Vec<String>>>,
    /// Pictures senders uploaded, beside widgets.json (`widgets.uploads/`).
    uploads: crate::uploads::Uploads,
    missing_art: Arc<Mutex<BTreeMap<String, u64>>>,
}
impl Widgets {
    /// Senders' uploaded pictures (notes use them too).
    pub fn uploads(&self) -> &crate::uploads::Uploads {
        &self.uploads
    }
    /// The display hub it sends through (a plugin's background work reaches the page this way).
    pub fn hub(&self) -> &Hub {
        &self.hub
    }

    pub fn new(hub: Hub, path: PathBuf) -> Self {
        let mut records: BTreeMap<String, Widget> =
            std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // a sender's large is the whole shelf, as it was before the center was a place
        for w in records.values_mut() {
            if w.size == Some(Size::Large) {
                w.size = Some(Size::Wide);
            }
        }
        let mut preferences: BTreeMap<String, Preference> = std::fs::read(path.with_extension("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // once: a large he chose before the center existed meant the whole shelf (2026-12-04)
        let migrated = path.with_extension("preferences.wide");
        if !migrated.exists() {
            for p in preferences.values_mut() {
                if p.size == Some(Size::Large) {
                    p.size = Some(Size::Wide);
                }
            }
            let saved = serde_json::to_vec(&preferences)
                .ok()
                .is_some_and(|b| std::fs::write(path.with_extension("preferences.json"), b).is_ok());
            if saved {
                let _ = std::fs::write(&migrated, "large became wide; large is the center now\n");
            }
        }
        let center = crate::center::Center::new(path.with_extension("center.json"), hub.clone());
        let rotations = std::fs::read(path.with_extension("rotations.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // the last backlog titles seen, kept across restarts so spoken game names resolve
        let backlog_seed: Vec<String> = std::fs::read(path.with_extension("backlog-cache.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let this = Self {
            center,
            preferences: Arc::new(Mutex::new(preferences)),
            inner: Arc::new(Mutex::new(records)),
            published_catalog: Arc::new(Mutex::new(Vec::new())),
            hub,
            rotations: Arc::new(Mutex::new(rotations)),
            configured: Arc::new(Mutex::new(Vec::new())),
            backlog_cache: Arc::new(Mutex::new(backlog_seed)),
            missing_art: Default::default(),
            uploads: crate::uploads::Uploads::new(path.with_extension("uploads")),
            path,
        };
        this.publish_preferences();
        this.publish_rotations();
        this.expire();
        this.publish(&this.inner.lock().unwrap());
        this
    }
    /// The backlog widget contributes its current titles, and the ones it carried before the
    /// sender went quiet: the widget expires with its TTL but the cache keeps his spoken game
    /// names resolving (issue #96). A title he removed from the backlog keeps resolving too —
    /// the sender going quiet is the common case; a dropped game is the rare one.
    pub fn backlog_vocabulary(&self) -> Vec<crate::vocabulary::Entry> {
        let mut entries: Vec<crate::vocabulary::Entry> = self.all().into_iter().filter_map(|widget| match widget.content {
            Content::Checklist { label, items } if is_backlog(&widget.id, &label) => Some(items),
            _ => None,
        }).flatten().map(|item| crate::vocabulary::Entry {
            id: item.text.clone(),
            name: item.text,
            aliases: Vec::new(),
            pronunciation: None,
        }).collect();
        let mut seen: std::collections::BTreeSet<String> =
            entries.iter().map(|e| crate::vocabulary::normalize(&e.name)).collect();
        for name in self.backlog_cache.lock().unwrap().iter() {
            if seen.insert(crate::vocabulary::normalize(name)) {
                entries.push(crate::vocabulary::Entry {
                    id: name.clone(),
                    name: name.clone(),
                    aliases: Vec::new(),
                    pronunciation: None,
                });
            }
        }
        entries
    }
    /// The last backlog list seen, unioned into the cache and saved. Cheap on every backlog
    /// publish: that's a few writes a day against years of resolvable names.
    fn remember_backlog(&self, items: &[CheckItem]) {
        let mut cache = self.backlog_cache.lock().unwrap();
        let before = cache.len();
        for item in items {
            if !cache.iter().any(|c| c == &item.text) {
                cache.push(item.text.clone());
            }
        }
        if cache.len() == before {
            return;
        }
        cache.sort();
        let path = self.path.with_extension("backlog-cache.json");
        let tmp = path.with_extension("backlog-cache.json.tmp");
        let result = serde_json::to_vec(&*cache)
            .map_err(std::io::Error::other)
            .and_then(|b| std::fs::write(&tmp, b))
            .and_then(|_| std::fs::rename(&tmp, &path));
        if let Err(e) = result {
            tracing::warn!("saving the backlog vocabulary cache: {e}");
        }
    }

    pub fn all(&self) -> Vec<Widget> {
        self.expire();
        self.inner.lock().unwrap().values().cloned().collect()
    }
    pub fn preferences(&self) -> BTreeMap<String, Preference> {
        self.preferences.lock().unwrap().clone()
    }
    pub fn catalog(&self) -> Vec<catalog::Entry> {
        self.catalog_for(&self.inner.lock().unwrap())
    }
    fn catalog_for(&self, widgets: &BTreeMap<String, Widget>) -> Vec<catalog::Entry> {
        let now = now_ms();
        let live = widgets.values().filter(|w| w.expires_ms > now)
            .map(|w| format!("sender/{}/{}", w.source, w.id)).collect();
        let referenced = self.preferences().into_keys()
            .chain(self.rotations().into_iter().flat_map(|rotation| rotation.widgets))
            .chain(self.hub.scenes.list().into_values().flat_map(|scene| scene.widgets.into_keys()));
        catalog::entries(live, referenced)
    }
    pub fn publish_catalog(&self) {
        self.publish_catalog_for(&self.inner.lock().unwrap());
    }
    fn publish_catalog_for(&self, widgets: &BTreeMap<String, Widget>) {
        let entries = self.catalog_for(widgets);
        let mut previous = self.published_catalog.lock().unwrap();
        if *previous != entries {
            self.hub.send(json!({"t":"widget_catalog", "entries":entries}));
            *previous = entries;
        }
    }
    /// A widget that stays off until he asks for it (the debug widget): hidden unless he has
    /// already made a choice for it, which stands.
    pub fn hide_by_default(&self, id: &str) {
        let mut prefs = self.preferences.lock().unwrap();
        if prefs.contains_key(id) {
            return;
        }
        let mut next = prefs.clone();
        next.insert(id.to_string(), Preference { hidden: true, ..Default::default() });
        if let Err(e) = self.save_preferences(&next) {
            tracing::warn!("widget preferences: {e}");
        }
        *prefs = next;
        drop(prefs);
        self.publish_preferences();
    }
    fn publish_preferences(&self) {
        self.hub.send(json!({"t":"widget_preferences", "preferences":self.preferences()}));
        self.publish_catalog();
    }
    /// glassd.toml's rotations, under what he's asked for by voice.
    pub fn set_configured_rotations(&self, rotations: Vec<WidgetRotation>) {
        *self.configured.lock().unwrap() = rotations;
        self.publish_rotations();
    }
    /// Every corner rotation in force: his, then the configured ones for corners he hasn't set.
    pub fn rotations(&self) -> Vec<WidgetRotation> {
        let mine = self.rotations.lock().unwrap().clone();
        let configured = self.configured.lock().unwrap().clone();
        let mut all: Vec<WidgetRotation> =
            configured.into_iter().filter(|c| !mine.iter().any(|m| m.slot == c.slot)).collect();
        all.extend(mine);
        all.retain(|r| !r.widgets.is_empty());
        all
    }
    fn publish_rotations(&self) {
        self.hub.send(json!({"t":"widget_rotations", "slots":self.rotations()}));
        self.publish_catalog();
    }
    /// Share one corner between widgets, taking turns every `seconds`, pinned or not: what he asks
    /// for when his pins outgrow the corners. Unhides any he'd hidden, so each gets its turn.
    pub fn rotate(&self, slot: &str, targets: &[String], seconds: Option<u64>) -> Result<String, String> {
        if !SLOTS.contains(&slot) {
            return Err("slot must be top-left, top-right, bottom-left or bottom-right".into());
        }
        let mut ids = Vec::new();
        for t in targets {
            let id = self.resolve(t)?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.len() < 2 {
            return Err(
                "a rotation needs at least two widgets; to put one widget in a corner use configure_widget".into()
            );
        }
        let seconds = seconds.unwrap_or(30).clamp(5, 3600);
        {
            let mut prefs = self.preferences.lock().unwrap();
            for id in &ids {
                if let Some(p) = prefs.get_mut(id) {
                    p.hidden = false;
                }
            }
            let snapshot = prefs.clone();
            drop(prefs);
            self.save_preferences(&snapshot)?;
        }
        self.publish_preferences();
        self.save_rotation(WidgetRotation { slot: slot.into(), widgets: ids.clone(), seconds })?;
        Ok(format!(
            "{} take turns in the {} corner, every {seconds} seconds.",
            ids.iter().map(|i| name_of(i)).collect::<Vec<_>>().join(", "),
            slot.replace('-', " ")
        ))
    }
    /// Stop sharing a corner (his rotation, or a configured one).
    pub fn stop_rotation(&self, slot: &str) -> Result<String, String> {
        if !SLOTS.contains(&slot) {
            return Err("slot must be top-left, top-right, bottom-left or bottom-right".into());
        }
        if !self.rotations().iter().any(|r| r.slot == slot) {
            return Ok(format!("Nothing rotates in the {} corner.", slot.replace('-', " ")));
        }
        self.save_rotation(WidgetRotation { slot: slot.into(), widgets: Vec::new(), seconds: 30 })?;
        Ok(format!("The {} corner stopped rotating.", slot.replace('-', " ")))
    }
    fn save_rotation(&self, rotation: WidgetRotation) -> Result<(), String> {
        let mut mine = self.rotations.lock().unwrap();
        let mut next = mine.clone();
        next.retain(|r| r.slot != rotation.slot);
        next.push(rotation);
        let path = self.path.with_extension("rotations.json");
        let tmp = self.path.with_extension("rotations.json.tmp");
        serde_json::to_vec(&next)
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&tmp, b).map_err(|e| e.to_string()))
            .and_then(|_| std::fs::rename(tmp, path).map_err(|e| e.to_string()))?;
        *mine = next;
        drop(mine);
        self.publish_rotations();
        Ok(())
    }
    fn save_preferences(&self, prefs: &BTreeMap<String, Preference>) -> Result<(), String> {
        let path = self.path.with_extension("preferences.json");
        let tmp = self.path.with_extension("preferences.json.tmp");
        serde_json::to_vec(prefs)
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&tmp, b).map_err(|e| e.to_string()))
            .and_then(|_| std::fs::rename(tmp, path).map_err(|e| e.to_string()))
    }
    /// A widget's full id from how it's named ("forecast", "music", or "sender/hermes/week-dinners").
    pub fn resolve(&self, target: &str) -> Result<String, String> {
        let target = target.trim();
        let entries = self.catalog();
        if entries.iter().any(|entry| entry.id == target) {
            return Ok(target.to_string());
        }
        if let Some(id) = crate::plugin::registry().widget_alias(target) {
            return Ok(id);
        }
        self.by_name(target, &entries)
    }
    /// Stable names and aliases take precedence. Older senders' labels still work as a fallback
    /// for a spoken request, without changing the name shown in the catalog.
    fn by_name(&self, said: &str, entries: &[catalog::Entry]) -> Result<String, String> {
        const FILLER: [&str; 8] = ["the", "my", "a", "an", "widget", "widgets", "card", "readout"];
        let norm = |s: &str| {
            let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
            s.split_whitespace().filter(|w| !FILLER.contains(w)).collect::<Vec<_>>().join(" ")
        };
        let wanted = norm(said.rsplit('/').next().unwrap_or(said));
        let unknown = || format!("unknown widget {said}; call list_widgets for its exact id");
        if wanted.is_empty() {
            return Err(unknown());
        }
        let stable: BTreeMap<_, _> = entries.iter().map(|entry| {
            let names = [entry.name.as_str(), entry.id.rsplit('/').next().unwrap_or(&entry.id)]
                .into_iter().chain(entry.aliases.iter().map(String::as_str)).map(norm).collect::<Vec<_>>();
            (entry.id.as_str(), names)
        }).collect();
        let mut found: Vec<_> = stable.iter().filter(|(_, names)| names.contains(&wanted)).map(|(&id, _)| id).collect();
        if found.is_empty() {
            let live_labels: BTreeMap<_, _> = self.all().into_iter().filter_map(|w| {
                let id = format!("sender/{}/{}", w.source, w.id);
                let fields = serde_json::to_value(w.content).ok()?;
                Some((id, norm(fields["label"].as_str()?)))
            }).collect();
            found = stable.keys().copied().filter(|id| live_labels.get(*id) == Some(&wanted)).collect();
            if found.is_empty() {
                let words = |a: &str, b: &str| !b.is_empty() && format!(" {a} ").contains(&format!(" {b} "));
                found = stable.iter().filter(|(id, names)| {
                    names.iter().chain(live_labels.get(**id)).any(|name| words(name, &wanted) || words(&wanted, name))
                }).map(|(&id, _)| id).collect();
            }
        }
        match found.as_slice() {
            [one] => Ok((*one).to_string()),
            [] => Err(unknown()),
            many => Err(format!(
                "\"{said}\" could be {}; ask which",
                entries.iter().filter(|entry| many.contains(&entry.id.as_str()))
                    .map(|entry| entry.name.as_str()).collect::<Vec<_>>().join(" or ")
            )),
        }
    }

    /// Display overrides belong to the household, not to the sender's record or its TTL.
    pub fn configure(
        &self,
        target: &str,
        action: &str,
        tier: Option<Tier>,
        slot: Option<&str>,
        size: Option<Size>,
    ) -> Result<String, String> {
        if slot.is_some_and(|s| !PLACES.contains(&s)) {
            return Err("slot must be a corner (top-left, top-right, bottom-left, bottom-right), shelf-left, shelf-right, shelf (the whole shelf) or center".into());
        }
        // Legacy callers use pin/place; the model and voice rules use one operation.
        let action = match action {
            "pin" | "place" => "show",
            other => other,
        };
        let id = self.resolve(target)?;
        let mut prefs = self.preferences.lock().unwrap();
        let mut next = prefs.clone();
        if action == "reset" {
            next.remove(&id);
        } else {
            let pref = next.entry(id.clone()).or_default();
            match action {
                "show" => { pref.pinned = true; pref.hidden = false; },
                "unpin" => { pref.pinned = false; pref.hidden = false; },
                "hide" => { pref.hidden = true; pref.pinned = false; },
                "tier" if tier.is_some() => pref.tier = tier,
                "size" if size.is_some() => pref.size = size,
                _ => return Err("action must be show, unpin, hide, reset, tier (with ambient/activity) or size (with small/medium/wide/large)".into()),
            }
            // the whole shelf and the center are sizes; a corner or a half of the shelf is a place
            let (slot, size) = match slot {
                Some("shelf") => (None, Some(Size::Wide)),
                Some("center") => (None, Some(Size::Large)),
                other => (other, size),
            };
            if let Some(slot) = slot {
                pref.slot = Some(slot.into());
                // his newest ask wins: a corner now outranks a shelf size he chose before ("put
                // Hermes on the shelf", then "move Hermes to the top" left it on the shelf)
                if size.is_none() {
                    pref.size = None;
                }
            }
            if matches!(action, "show" | "size") && size.is_some() {
                pref.size = size;
            }
            // and the shelf or the center now outranks a corner or half he chose before
            if matches!(action, "show" | "size")
                && slot.is_none()
                && matches!(size, Some(Size::Medium | Size::Wide | Size::Large))
            {
                pref.slot = None;
            }
            if matches!(action, "show" | "size") {
                pref.at_ms = Some(crate::clock::now_ms());
            }
            // the video's place is its size: a corner means its small form there, unless a size
            // came with it ("make the video big" takes it back to the shelf)
            if id == "local/video" && slot.is_some() && size.is_none() {
                pref.size = Some(Size::Small);
            }
        }
        let path = self.path.with_extension("preferences.json");
        let tmp = self.path.with_extension("preferences.json.tmp");
        serde_json::to_vec(&next)
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&tmp, b).map_err(|e| e.to_string()))
            .and_then(|_| std::fs::rename(tmp, path).map_err(|e| e.to_string()))?;
        let saved_slot = next.get(&id).and_then(|p| p.slot.clone());
        *prefs = next;
        drop(prefs);
        self.publish_preferences();
        let label = match id.as_str() {
            "local/weather" => "the weather widget",
            "local/timer" => "the timer widget",
            "local/notes" => "the notes widget",
            "local/forecast" => "the forecast",
            "local/agenda" => "the agenda",
            "local/video" => "the video",
            crate::debugfeed::ID => "the debug widget",
            _ => &crate::plugin::registry().widget_name(&id).map(|w| w.label).unwrap_or_else(|| id.clone()),
        };
        Ok(match action {
            "show" => format!(
                "Enabled {label}{}. It will stay enabled{}.",
                saved_slot.as_deref().map(|s| format!(" at the {s}")).unwrap_or_default(),
                if id == "local/weather" { "; forecast refreshes automatically" } else { " when it has data" }
            ),
            "unpin" => format!("Automatic display restored for {label}."),
            "hide" => format!("Hidden {label}. Attention alerts will still appear."),
            "reset" => format!("Restored automatic display for {label}."),
            "size" => format!("Resized {label}."),
            _ => format!("Updated the tier for {label}."),
        })
    }
    fn publish(&self, m: &BTreeMap<String, Widget>) {
        self.hub.send(json!({"t":"widgets", "widgets":m.values().collect::<Vec<_>>() }));
        self.publish_catalog_for(m);
    }
    fn save(&self, m: &BTreeMap<String, Widget>) {
        let tmp = self.path.with_extension("json.tmp");
        let result = serde_json::to_vec(m)
            .map_err(std::io::Error::other)
            .and_then(|b| std::fs::write(&tmp, b))
            .and_then(|_| std::fs::rename(&tmp, &self.path));
        if let Err(e) = result {
            tracing::error!("saving widgets: {e}");
        }
        self.publish(m);
    }
    pub fn list(&self, source: &str) -> Vec<Widget> {
        self.expire();
        self.inner.lock().unwrap().values().filter(|w| w.source == source).cloned().collect()
    }
    pub fn put(&self, source: &str, id: &str, n: Incoming) -> Result<Widget, String> {
        self.put_with(source, id, n, true)
    }
    /// The same, without writing widgets.json: for readings refreshed every few seconds that glassd
    /// rebuilds on start anyway (the glass's own health), to spare the SD card.
    pub fn put_live(&self, source: &str, id: &str, n: Incoming) -> Result<Widget, String> {
        self.put_with(source, id, n, false)
    }
    // One warning per sender and picture per hour. Bound the cache even for a
    // sender cycling through new names on every refresh.
    fn warn_missing(&self, source: &str, picture: &str, now: u64) -> bool {
        let mut warnings = self.missing_art.lock().unwrap();
        warnings.retain(|_, until| *until > now);
        let key = format!("{source}/{picture}");
        if warnings.len() >= 512 || warnings.contains_key(&key) {
            return false;
        }
        warnings.insert(key, now + 3_600_000);
        true
    }
    fn put_with(&self, source: &str, id: &str, mut n: Incoming, persist: bool) -> Result<Widget, String> {
        if !valid_key(source) || !valid_key(id) {
            return Err("source and id must be 1–40 ASCII letters, digits, hyphens or underscores".into());
        }
        let now = now_ms();
        let (ttl_limit, default_expiry) = match &n.content {
            Content::Countdown { ends_ms, .. } => (
                MAX_COUNTDOWN_SECONDS + COUNTDOWN_GRACE_SECONDS,
                if *ends_ms > now + MAX_WIDGET_TTL_SECONDS * 1000 {
                    *ends_ms + COUNTDOWN_GRACE_SECONDS * 1000
                } else {
                    now + 3_600_000
                },
            ),
            _ => (MAX_WIDGET_TTL_SECONDS, now + 3_600_000),
        };
        let expires = n.expires_ms.unwrap_or_else(|| match n.ttl {
            Some(ttl) => now + ttl.clamp(10, ttl_limit) * 1000,
            None => default_expiry,
        });
        if expires <= now || expires > now + ttl_limit * 1000 {
            return Err(if ttl_limit == MAX_WIDGET_TTL_SECONDS {
                "expires_ms must be in the next seven days".into()
            } else {
                "expires_ms must be in the next 366 days plus one minute".into()
            });
        }
        if let Some(icon) = &n.icon
            && !crate::icons::known(icon)
        {
            return Err(format!("unknown icon {icon:?}; use a Bootstrap Icons name, e.g. thermometer-half"));
        }
        // its own uploaded pictures (`@name`), kept as long as this record
        let board = matches!(n.content, Content::List { .. });
        for art in pictures_of(&mut n.content) {
            if let Some(found) = self.uploads.resolve(source, art, expires) {
                match found {
                    Ok(path) => *art = path,
                    Err(_) if board => {
                        // Row pictures are optional. Validation drops the empty reference,
                        // and the next refresh still checks for a new upload.
                        let picture = art.split('?').next().unwrap_or_default();
                        if self.warn_missing(source, picture, now) {
                            tracing::warn!("{source} widget {id}: missing picture {picture}, showing row without art");
                        }
                        art.clear();
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        validate(&mut n.content, now)?;
        let mut m = self.inner.lock().unwrap();
        m.retain(|_, w| w.expires_ms > now);
        let key = format!("{source}/{id}");
        if !m.contains_key(&key) && (m.values().filter(|w| w.source == source).count() >= 4 || m.len() >= 32) {
            return Err("widget quota reached (4 per source, 32 total)".into());
        }
        // things in progress ask for activity space by default; readouts stay ambient
        let tier = n.tier.unwrap_or(match &n.content {
            Content::Countdown { .. } | Content::Progress { .. } => Tier::Activity,
            _ => Tier::Ambient,
        });
        let w = Widget {
            tier: Some(tier),
            source: source.into(),
            id: id.into(),
            content: n.content,
            expires_ms: expires,
            priority: n.priority.min(10),
            // the center is his to give: a sender's large is the whole shelf
            size: n.size.map(|s| if s == Size::Large { Size::Wide } else { s }),
            icon: n.icon,
        };
        // the backlog's titles feed the spoken-name cache even once this record expires;
        // remember_backlog takes only its own lock, so holding the store here is safe
        if let Content::Checklist { label, items } = &w.content {
            if is_backlog(&w.id, label) {
                self.remember_backlog(items);
            }
        }
        m.insert(key, w.clone());
        if persist {
            self.save(&m);
        } else {
            self.publish(&m);
        }
        Ok(w)
    }
    pub fn delete(&self, source: &str, id: &str) -> bool {
        let mut m = self.inner.lock().unwrap();
        let removed = m.remove(&format!("{source}/{id}")).is_some();
        if removed {
            self.save(&m);
        }
        removed
    }
    pub fn expire(&self) {
        let mut m = self.inner.lock().unwrap();
        let before = m.len();
        m.retain(|_, w| w.expires_ms > now_ms());
        if before != m.len() {
            self.save(&m);
        }
        drop(m);
        // a picture's own time, or its last note's or widget's, whichever is later
        self.uploads.expire();
    }
}
/// The backlog widget by id or label: the checklist whose rows are game titles.
fn is_backlog(id: &str, label: &str) -> bool {
    crate::vocabulary::normalize(id) == "backlog" || crate::vocabulary::normalize(label) == "gamer backlog"
}
/// A picture path the page may load: glassd's own copies only, never another host. An uploads
/// path has been checked against its sender's own pictures already (`pictures_of`).
fn own_art(a: &str) -> bool {
    let tail = |prefix: &str, extra: &str| {
        a.strip_prefix(prefix).is_some_and(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c)))
    };
    crate::plugin::registry().serves_art(a) || tail(crate::art::PATH, ".?=") || tail(crate::uploads::PATH, "/-_.?=")
}
/// Every picture a record names, for resolving its sender's `@name`s.
fn pictures_of(c: &mut Content) -> Vec<&mut String> {
    match c {
        Content::Stat { art, .. } | Content::Story { art, .. } | Content::NowPlaying { art, .. } => {
            art.as_mut().into_iter().collect()
        }
        Content::List { items, .. } => items.iter_mut().filter_map(|i| i.art.as_mut()).collect(),
        Content::Gallery { pictures, .. } => pictures.iter_mut().map(|p| &mut p.art).collect(),
        _ => Vec::new(),
    }
}

/// Trims every text field to what the display has room for and rejects what it can't draw.
fn validate(c: &mut Content, now: u64) -> Result<(), String> {
    let finite = |x: f64, what: &str| if x.is_finite() { Ok(()) } else { Err(format!("{what} must be a number")) };
    // corners and the shelf show the first five; full screen ("show the AI server") shows them all
    let rows = |n: usize| if (1..=12).contains(&n) { Ok(()) } else { Err("items must have 1 to 12 rows".to_string()) };
    let opt = |o: &mut Option<String>, n: usize| {
        if let Some(s) = o {
            *s = clean(s, n);
            if s.is_empty() {
                *o = None;
            }
        }
    };
    // A caps line is uppercased here: a page never decides whether a word is uppercase, and a
    // sender shouldn't have to shout. Trimming to the room it has is `opt`'s business.
    let caps = |o: &mut Option<String>, n: usize| {
        opt(o, n);
        if let Some(s) = o {
            *s = s.to_uppercase();
        }
    };
    let label = match c {
        Content::Stat { value, label, art } => {
            *value = clean(value, 12);
            if value.is_empty() {
                return Err("value is required".into());
            }
            if art.as_ref().is_some_and(|a| !own_art(a)) {
                *art = None;
            }
            label
        }
        Content::Countdown { ends_ms, label } => {
            if *ends_ms <= now || *ends_ms > now + MAX_COUNTDOWN_SECONDS * 1000 {
                return Err("ends_ms must be in the next 366 days".into());
            }
            label
        }
        Content::List { label, items, dense, detail, style: _ } => {
            rows(items.len())?;
            caps(detail, 32);
            // A dense list is the debug kind: more rows, smaller, words first. Its rows are lines
            // of text; a caps line over them or under their numbers is not what it's for.
            if *dense {
                for i in items.iter_mut() {
                    i.kicker = None;
                    i.sub = None;
                }
            }
            for i in items.iter_mut() {
                // the page cuts a row to the room it has, so a long row (a headline) keeps its words;
                // a dense row wraps, so it may carry more
                i.text = clean(&i.text, if *dense { 160 } else { 100 });
                // a kicker is caps over the row's words, so it is short by design: a machine and an
                // agent, not a sentence about them
                caps(&mut i.kicker, 28);
                // a row's value can be a status with its time ("Working · 31m"), longer than a stat's
                opt(&mut i.value, 20);
                // what a value counts is the other caps line, and gets the same room a kicker has
                caps(&mut i.sub, 28);
                // whose row: an agent's own name, kept as the sender spells it, since that is the
                // name the page looks its colour up under
                opt(&mut i.source, 20);
                if i.art.as_ref().is_some_and(|a| !own_art(a)) {
                    i.art = None;
                }
                if i.text.is_empty() {
                    return Err("every row needs text".into());
                }
                if let Some(p) = &i.points
                    && (!(2..=24).contains(&p.len()) || !p.iter().all(|x| x.is_finite()))
                {
                    return Err("a row's points must be 2 to 24 numbers".into());
                }
            }
            label
        }
        Content::Checklist { label, items } => {
            rows(items.len())?;
            for i in items.iter_mut() {
                i.text = clean(&i.text, 40);
                if i.text.is_empty() {
                    return Err("every row needs text".into());
                }
            }
            label
        }
        Content::Progress { label, percent, detail } => {
            finite(*percent, "percent")?;
            *percent = percent.clamp(0.0, 100.0);
            opt(detail, 24);
            label
        }
        Content::Trend { label, points, unit, detail, style: _ } => {
            if !(2..=48).contains(&points.len()) {
                return Err("points must have 2 to 48 numbers".into());
            }
            for p in points.iter() {
                finite(*p, "every point")?;
            }
            opt(unit, 4);
            caps(detail, 32);
            label
        }
        Content::Meter { label, value, min, max, unit } => {
            finite(*value, "value")?;
            finite(*min, "min")?;
            finite(*max, "max")?;
            if min >= max {
                return Err("min must be below max".into());
            }
            opt(unit, 4);
            label
        }
        Content::Gauges { label, gauges, detail } => {
            if !(1..=4).contains(&gauges.len()) {
                return Err("gauges must have 1 to 4 entries".into());
            }
            for g in gauges.iter_mut() {
                finite(g.value, "value")?;
                g.value = g.value.clamp(0.0, 100.0);
                g.label = clean(&g.label, 12);
                g.text = clean(&g.text, 10);
                if g.label.is_empty() || g.text.is_empty() {
                    return Err("every gauge needs a label and text".into());
                }
                if let Some(p) = &g.points
                    && (!(2..=48).contains(&p.len()) || !p.iter().all(|x| x.is_finite()))
                {
                    return Err("a gauge's points must be 2 to 48 numbers".into());
                }
            }
            opt(detail, 40);
            label
        }
        Content::Story { headline, label, sub, detail, art } => {
            *headline = clean(headline, 200);
            opt(sub, 300);
            opt(detail, 24);
            if art.as_ref().is_some_and(|a| !own_art(a)) {
                *art = None;
            }
            if headline.is_empty() {
                return Err("headline is required".into());
            }
            label
        }
        Content::NowPlaying { title, artist, label, art } => {
            *title = clean(title, 60);
            opt(artist, 40);
            if art.as_ref().is_some_and(|a| !own_art(a)) {
                *art = None;
            }
            if title.is_empty() {
                return Err("title is required".into());
            }
            label
        }
        Content::Gallery { label, pictures, seconds } => {
            if !(1..=12).contains(&pictures.len()) {
                return Err("pictures must have 1 to 12 pictures".into());
            }
            for p in pictures.iter_mut() {
                if !own_art(&p.art) {
                    return Err(
                        "a gallery's pictures are your own uploads: \"@<name>\" (PUT /api/pictures/<source>/<name>)"
                            .into(),
                    );
                }
                opt(&mut p.caption, 80);
            }
            *seconds = (*seconds).clamp(8, 600);
            label
        }
    };
    *label = clean(label, 24);
    if label.is_empty() {
        return Err("label is required".into());
    }
    Ok(())
}
pub(crate) fn valid_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn clean(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string()
}

/// A count as she'd show it on a widget: 35, 1.2k, 390k, 2.1M.
pub(crate) fn thousands(v: f64) -> String {
    match v.abs() {
        a if a < 1000.0 => format!("{v:.0}"),
        a if a < 10_000.0 => format!("{:.1}k", v / 1000.0),
        a if a < 1_000_000.0 => format!("{:.0}k", v / 1000.0),
        _ => format!("{:.1}M", v / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Widgets {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Widgets::new(
            Hub::new(),
            std::env::temp_dir().join(format!(
                "glass-widgets-{}-{}-{}.json",
                std::process::id(),
                now_ms(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            )),
        )
    }
    #[test]
    #[cfg(feature = "sonos")] // "music" is the Sonos plugin's widget
    fn corners_he_asks_to_share_rotate_persist_and_override_the_config() {
        let s = store();
        s.set_configured_rotations(vec![WidgetRotation {
            slot: "bottom-left".into(),
            widgets: vec!["local/weather".into(), "local/agenda".into()],
            seconds: 30,
        }]);
        s.configure("forecast", "hide", None, None, None).unwrap();
        let said = s.rotate("top-left", &["forecast".into(), "music".into(), "forecast".into()], Some(2)).unwrap();
        assert_eq!(said, "forecast, music take turns in the top left corner, every 5 seconds.");
        // hidden members come back so each gets its turn
        assert!(!s.preferences()["local/forecast"].hidden);
        let all = s.rotations();
        assert_eq!(all.len(), 2);
        assert!(s.rotate("top-left", &["forecast".into()], None).is_err());
        assert!(s.rotate("middle", &["forecast".into(), "music".into()], None).is_err());
        // saved, and replayed to the page
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert_eq!(restored.rotations().len(), 1);
        assert!(restored.hub.snapshot().iter().any(|f| f.contains("widget_rotations") && f.contains("top-left")));
        // stopping the configured corner's rotation holds over glassd.toml
        assert_eq!(s.stop_rotation("bottom-left").unwrap(), "The bottom left corner stopped rotating.");
        assert!(s.rotations().iter().all(|r| r.slot != "bottom-left"));
        assert_eq!(s.stop_rotation("bottom-right").unwrap(), "Nothing rotates in the bottom right corner.");
        for ext in ["preferences.json", "rotations.json"] {
            let _ = std::fs::remove_file(s.path.with_extension(ext));
        }
    }

    #[test]
    fn roundtrip_update_delete_and_expiry() {
        let s = store();
        let n = || {
            serde_json::from_value(json!({"kind":"stat","value":"68°","label":"Inside","ttl":30,"priority":3})).unwrap()
        };
        s.put("test", "temp", n()).unwrap();
        let latest = s.put("test", "temp", n()).unwrap();
        assert_eq!(s.list("test").len(), 1);
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert_eq!(restored.list("test")[0].expires_ms, latest.expires_ms);
        assert!(s.list("other").is_empty());
        assert!(s.delete("test", "temp"));
        assert!(!s.delete("test", "temp"));
        let mut expired = n();
        expired.expires_ms = Some(now_ms() - 1);
        assert!(s.put("test", "old", expired).is_err());
        let _ = std::fs::remove_file(&s.path);
    }
    #[test]
    fn long_countdowns_survive_reload_and_keep_their_own_expiry_limit() {
        let s = store();
        let now = now_ms();
        let ends = now + 19 * 86_400_000;
        let countdown = |ends_ms| json!({"kind":"countdown","label":"Christmas","ends_ms":ends_ms});
        let saved = s.put("test", "christmas", serde_json::from_value(countdown(ends)).unwrap()).unwrap();
        assert_eq!(saved.expires_ms, ends + COUNTDOWN_GRACE_SECONDS * 1000);
        let restored = Widgets::new(Hub::new(), s.path.clone());
        let stored = &restored.list("test")[0];
        assert!(matches!(stored.content, Content::Countdown { ends_ms, .. } if ends_ms == ends));
        assert_eq!(stored.expires_ms, saved.expires_ms);

        let mut next_year = countdown(now + MAX_COUNTDOWN_SECONDS * 1000);
        next_year["ttl"] = (MAX_COUNTDOWN_SECONDS + COUNTDOWN_GRACE_SECONDS).into();
        assert!(s.put("test", "next-year", serde_json::from_value(next_year).unwrap()).is_ok());

        let mut short = countdown(now + 60_000);
        short["expires_ms"] = (now + 120_000).into();
        let short = s.put("test", "short", serde_json::from_value(short).unwrap()).unwrap();
        assert_eq!(short.expires_ms, now + 120_000);

        let over_limit = countdown(now + (MAX_COUNTDOWN_SECONDS + 60) * 1000);
        assert!(s.put("test", "too-far", serde_json::from_value(over_limit).unwrap()).is_err());
        let stat = json!({"kind":"stat","value":"42","label":"Reading","expires_ms":ends});
        assert!(s.put("test", "stat", serde_json::from_value(stat).unwrap()).is_err());
        let _ = std::fs::remove_file(&s.path);
    }

    #[test]
    fn pin_preferences_persist_and_replay_without_changing_records() {
        let s = store();
        s.configure("timer", "pin", None, Some("top-right"), None).unwrap();
        assert!(s.preferences()["local/timer"].pinned);
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert!(restored.preferences()["local/timer"].pinned);
        assert_eq!(restored.preferences()["local/timer"].slot.as_deref(), Some("top-right"));
        assert!(s.configure("timer", "place", None, Some("middle"), None).is_err());
        s.configure("timer", "place", None, Some("bottom-left"), None).unwrap();
        assert_eq!(s.preferences()["local/timer"].slot.as_deref(), Some("bottom-left"));
        assert!(restored.hub.snapshot().iter().any(|f| f.contains("widget_preferences")));
        s.configure("timer", "hide", None, None, None).unwrap();
        assert!(s.preferences()["local/timer"].hidden);
        assert!(!s.preferences()["local/timer"].pinned);
        s.configure("timer", "place", None, Some("top-left"), None).unwrap();
        assert!(s.preferences()["local/timer"].pinned);
        assert!(!s.preferences()["local/timer"].hidden);
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert!(restored.preferences()["local/timer"].pinned);
        assert!(!restored.preferences()["local/timer"].hidden);
        assert_eq!(restored.preferences()["local/timer"].slot.as_deref(), Some("top-left"));
        s.configure("timer", "reset", None, None, None).unwrap();
        assert!(s.preferences().is_empty());
        assert!(s.configure("missing", "pin", None, None, None).is_err());
        assert!(s.configure("timer", "tier", None, None, None).is_err());
        let _ = std::fs::remove_file(s.path.with_extension("preferences.json"));
    }
    #[test]
    fn show_pin_and_place_share_one_persistent_visibility_operation() {
        let s = store();
        for action in ["show", "pin", "place"] {
            s.configure("weather", "hide", None, None, None).unwrap();
            let reply = s.configure("weather", action, None, Some("bottom-left"), None).unwrap();
            assert!(reply.starts_with("Enabled"));
            let p = s.preferences()["local/weather"].clone();
            assert!(p.pinned);
            assert!(!p.hidden);
            assert_eq!(p.slot.as_deref(), Some("bottom-left"));
            s.configure("weather", "show", None, None, None).unwrap();
            assert_eq!(s.preferences()["local/weather"].slot.as_deref(), Some("bottom-left"));
        }
        assert!(s.configure("weather", "show", None, Some("middle"), None).is_err());
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert!(restored.preferences()["local/weather"].pinned);
        assert!(!restored.preferences()["local/weather"].hidden);
        let _ = std::fs::remove_file(s.path.with_extension("preferences.json"));
    }

    #[test]
    fn a_large_saved_before_the_center_becomes_wide_once() {
        let path = std::env::temp_dir().join(format!("glass-widgets-migrate-{}-{}.json", std::process::id(), now_ms()));
        let prefs = path.with_extension("preferences.json");
        std::fs::write(
            &prefs,
            r#"{"local/forecast":{"pinned":true,"hidden":false,"tier":null,"slot":null,"size":"large"}}"#,
        )
        .unwrap();
        let s = Widgets::new(Hub::new(), path.clone());
        assert!(s.preferences()["local/forecast"].size == Some(Size::Wide));
        // a large he asks for from now on is the center, and stays it
        s.configure("forecast", "show", None, Some("center"), None).unwrap();
        let again = Widgets::new(Hub::new(), path.clone());
        assert!(again.preferences()["local/forecast"].size == Some(Size::Large));
        // a sender's large is the whole shelf
        let w = s
            .put(
                "test",
                "news",
                serde_json::from_value(json!({"kind":"stat","value":"1","label":"N","size":"large"})).unwrap(),
            )
            .unwrap();
        assert!(w.size == Some(Size::Wide));
        for ext in ["preferences.json", "preferences.wide", "json"] {
            let _ = std::fs::remove_file(path.with_extension(ext));
        }
    }

    #[test]
    fn widgets_resolve_by_the_names_he_uses() {
        let s = store();
        let put = |source: &str, id: &str, kind: serde_json::Value| {
            s.put(source, id, serde_json::from_value(kind).unwrap()).unwrap()
        };
        put("glass", "hermes", json!({"kind":"list","label":"Hermes","items":[{"text":"idle"}]}));
        put("glass", "health", json!({"kind":"stat","value":"30%","label":"Glass health"}));
        put("prometheus", "temps", json!({"kind":"stat","value":"68°","label":"Inside"}));
        put("hermes", "week-dinners", json!({"kind":"list","label":"Dinners","items":[{"text":"Tacos"}]}));
        put("hermes", "recent-work", json!({"kind":"list","label":"Recent work","items":[{"text":"x"}]}));
        let id = |said: &str| s.resolve(said);
        assert_eq!(id("the Hermes widget").unwrap(), "sender/glass/hermes");
        // the id she half-remembered on 2026-12-04
        assert_eq!(id("sender/hermes/hermes").unwrap(), "sender/glass/hermes");
        assert_eq!(id("inside temperature").unwrap(), "sender/prometheus/temps");
        assert_eq!(id("dinners").unwrap(), "sender/hermes/week-dinners");
        assert_eq!(id("my glass health").unwrap(), "sender/glass/health");
        assert_eq!(id("forecast").unwrap(), "local/forecast");
        // "health" alone is glass health; "work" is recent work; nothing else is made up
        assert_eq!(id("health").unwrap(), "sender/glass/health");
        assert!(id("the toaster").is_err());
        assert!(id("the widget").is_err());
        // two that fit: she asks which, by name
        put("pulse", "glass-fleet", json!({"kind":"stat","value":"4","label":"Glass fleet"}));
        let err = id("glass").unwrap_err();
        assert!(err.contains("ask which"), "{err}");
        let _ = std::fs::remove_file(&s.path);
    }

    #[test]
    fn the_newest_ask_between_a_corner_and_the_shelf_wins() {
        let s = store();
        // on the shelf, then to a corner: the shelf size goes, so the page draws it in the corner
        s.configure("forecast", "show", None, None, Some(Size::Medium)).unwrap();
        s.configure("forecast", "show", None, Some("top-left"), None).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.as_deref() == Some("top-left") && p.size.is_none());
        // back to the shelf: the corner goes
        s.configure("forecast", "size", None, None, Some(Size::Wide)).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.is_none() && p.size == Some(Size::Wide));
        // the center and the whole shelf by name are sizes; a half of the shelf is a place
        s.configure("forecast", "show", None, Some("center"), None).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.is_none() && p.size == Some(Size::Large));
        s.configure("forecast", "show", None, Some("shelf-right"), None).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.as_deref() == Some("shelf-right") && p.size.is_none());
        s.configure("forecast", "show", None, Some("shelf"), None).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.is_none() && p.size == Some(Size::Wide));
        // the video plays in the center too (full screen is still the video tool's full_screen)
        s.configure("video", "show", None, Some("center"), None).unwrap();
        assert!(s.preferences()["local/video"].size == Some(Size::Large));
        assert!(s.preferences()["local/video"].slot.is_none());
        // a corner and a size asked together both hold; small keeps the corner it had
        s.configure("forecast", "show", None, Some("bottom-right"), Some(Size::Small)).unwrap();
        s.configure("forecast", "size", None, None, Some(Size::Small)).unwrap();
        let p = s.preferences()["local/forecast"].clone();
        assert!(p.slot.as_deref() == Some("bottom-right") && p.size == Some(Size::Small));
        // the video's corner still means its small form
        s.configure("video", "show", None, Some("top-right"), None).unwrap();
        assert!(s.preferences()["local/video"].size == Some(Size::Small));
        let _ = std::fs::remove_file(s.path.with_extension("preferences.json"));
    }

    #[test]
    fn todays_weather_and_the_seven_day_forecast_answer_to_their_own_names() {
        // Patrick keeps these as two widgets (2026-12-06); the names must never collide
        let s = store();
        for said in ["weather", "today's weather", "todays weather"] {
            assert_eq!(s.resolve(said).unwrap(), "local/weather", "{said:?}");
        }
        for said in ["forecast", "the week", "seven day forecast", "seven-day forecast", "7 day forecast"] {
            assert_eq!(s.resolve(said).unwrap(), "local/forecast", "{said:?}");
        }
    }

    #[test]
    fn new_kinds_validate_trim_and_keep_a_flat_wire_format() {
        let s = store();
        let put = |v: serde_json::Value| s.put("ci", "w", serde_json::from_value(v).unwrap());
        let list = put(json!({"kind":"list","label":"Deploys","size":"large","items":[{"text":"api","value":"ok","state":"ok"},{"text":"web"}]})).unwrap();
        let wire = serde_json::to_value(&list).unwrap();
        assert_eq!(wire["kind"], "list");
        assert_eq!(wire["items"][0]["state"], "ok");
        assert_eq!(wire["size"], "wide"); // a sender's large is the whole shelf
        assert!(wire["items"][1].get("value").is_none());
        assert!(put(json!({"kind":"list","label":"Too many","items":(0..13).map(|i| json!({"text":i.to_string()})).collect::<Vec<_>>()})).is_err());
        let p = put(json!({"kind":"progress","label":"Build","percent":140.0})).unwrap();
        assert!(matches!(p.content, Content::Progress { percent, .. } if percent == 100.0));
        assert!(matches!(p.tier, Some(Tier::Activity)));
        assert!(put(json!({"kind":"trend","label":"Temp","points":[1.0]})).is_err());
        assert!(put(json!({"kind":"trend","label":"Temp","points":[1.0,2.5],"unit":"degrees"})).is_ok());
        assert!(put(json!({"kind":"meter","label":"CO2","value":5.0,"min":10.0,"max":1.0})).is_err());
        let np = put(json!({"kind":"now_playing","title":"Song"})).unwrap();
        assert_eq!(serde_json::to_value(&np).unwrap()["label"], "Now playing");
        let np = put(json!({"kind":"now_playing","title":"Song","art":"https://tracker.example/pixel.png"})).unwrap();
        assert!(serde_json::to_value(&np).unwrap().get("art").is_none());
        assert!(put(json!({"kind":"checklist","label":"Doors","items":[{"text":"Front","ok":true}]})).is_ok());
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert!(matches!(restored.list("ci")[0].content, Content::Checklist { .. }));
        let with_icon = put(json!({"kind":"stat","value":"66°","label":"Inside","icon":"thermometer-half"})).unwrap();
        assert_eq!(serde_json::to_value(&with_icon).unwrap()["icon"], "thermometer-half");
        assert!(put(json!({"kind":"stat","value":"1","label":"x","icon":"https://example.com/i.svg"})).is_err());
        let _ = std::fs::remove_file(&s.path);
    }
    #[test]
    fn a_boards_rows_carry_who_they_are_and_what_their_numbers_count() {
        let s = store();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(300, 200, image::Rgb([1, 2, 3]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        s.uploads().put("axon", "lake", png.get_ref(), Some(60)).unwrap();
        let put = |v: serde_json::Value| s.put("axon", "w", serde_json::from_value(v).unwrap());
        let board = put(json!({"kind":"list","label":"Agent work","detail":"last 7 days","style":"bars",
            "items":[{"text":"Rename image sorting tools","kicker":"solcast · mac","value":"2.2M","source":"claude",
                "sub":"in 1.1M out 15k","state":"running","points":[0,14,38,2],"art":"@lake"},
                {"text":"Back up memories","value":"14"}]}))
            .unwrap();
        let wire = serde_json::to_value(&board).unwrap();
        // the window the numbers cover, how they're drawn, and each row's own two caps lines — all
        // uppercased by the server, so the page never has to decide
        assert_eq!(wire["detail"], "LAST 7 DAYS");
        assert_eq!(wire["style"], "bars");
        assert_eq!(wire["items"][0]["kicker"], "SOLCAST · MAC");
        assert_eq!(wire["items"][0]["sub"], "IN 1.1M OUT 15K");
        // a row's history and its picture travel together: the page puts the picture where it has
        // room and the graph where it doesn't, which is its business, not the server's
        assert_eq!(wire["items"][0]["points"], json!([0.0, 14.0, 38.0, 2.0]));
        // whose row it is rides along as the sender spells it, since that is the name the page
        // looks its colour up under
        assert_eq!(wire["items"][0]["source"], "claude");
        assert!(wire["items"][0]["art"].as_str().unwrap().starts_with("/uploads/"));
        assert!(wire["items"][1].get("kicker").is_none());
        // a kicker is short by design; a long one is cut to a kicker, not carried as a sentence
        let long = put(json!({"kind":"list","label":"Agent work","items":[
            {"text":"A row","kicker":"a machine name far too long to sit over a row of words"}]}))
            .unwrap();
        let kicker = serde_json::to_value(&long).unwrap()["items"][0]["kicker"].as_str().unwrap().to_string();
        assert!(kicker == kicker.to_uppercase() && kicker.chars().count() <= 28, "{kicker}");
        // a dense list is words first: its rows are lines, so the caps lines come off
        let dense = put(json!({"kind":"list","label":"Debug","dense":true,
            "items":[{"text":"a line","kicker":"hermes","sub":"41 s"}]}))
            .unwrap();
        let wire = serde_json::to_value(&dense).unwrap();
        assert!(wire["items"][0].get("kicker").is_none() && wire["items"][0].get("sub").is_none());
        // a trend says its window and how it's drawn; anything else is not a chart
        let t = put(json!({"kind":"trend","label":"Sessions","points":[0,3,11],
            "detail":"since monday","style":"bars"}))
            .unwrap();
        let wire = serde_json::to_value(&t).unwrap();
        assert_eq!(wire["detail"], "SINCE MONDAY");
        assert_eq!(wire["style"], "bars");
        assert!(
            serde_json::from_value::<Content>(json!({"kind":"trend","label":"x","points":[1,2],"style":"waves"})).is_err());
        let _ = std::fs::remove_file(&s.path);
    }
    #[test]
    fn backlog_titles_resolve_after_the_sender_goes_quiet() {
        let s = store();
        let cache_path = s.path.with_extension("backlog-cache.json");
        let put = |v: serde_json::Value| s.put("gamer", "gamer-backlog", serde_json::from_value(v).unwrap());
        put(json!({"kind":"checklist","label":"Gamer backlog","items":[{"text":"The Trail: Deep Water","ok":false},{"text":"Chrono Tripp","ok":false}]})).unwrap();
        assert_eq!(s.backlog_vocabulary().len(), 2);
        // the sender goes quiet: the widget expires, the names still resolve (issue #96)
        s.inner.lock().unwrap().iter_mut().for_each(|(_, w)| w.expires_ms = now_ms() - 1);
        s.expire();
        let names: Vec<String> = s.backlog_vocabulary().into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["Chrono Tripp".to_string(), "The Trail: Deep Water".to_string()]); // cache-only: sorted
        // and a restarted glassd loads the cache from disk
        let restored = Widgets::new(Hub::new(), s.path.clone());
        assert_eq!(restored.backlog_vocabulary().len(), 2);
        // a later publish adds to the cache without duplicating
        put(json!({"kind":"checklist","label":"Gamer backlog","items":[{"text":"The Trail: Deep Water","ok":false},{"text":"Outer Wilds","ok":false}]})).unwrap();
        let names: Vec<String> = s.backlog_vocabulary().into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["The Trail: Deep Water".to_string(), "Outer Wilds".to_string(), "Chrono Tripp".to_string()]);
        let _ = std::fs::remove_file(&s.path);
        let _ = std::fs::remove_file(&cache_path);
    }
    #[test]
    fn household_size_preference() {
        let s = store();
        s.configure("forecast", "size", None, None, Some(Size::Medium)).unwrap();
        assert!(s.preferences()["local/forecast"].size == Some(Size::Medium));
        assert!(s.configure("forecast", "size", None, None, None).is_err());
        s.configure("agenda", "show", None, None, Some(Size::Large)).unwrap();
        assert!(s.preferences()["local/agenda"].size == Some(Size::Large));
        let _ = std::fs::remove_file(s.path.with_extension("preferences.json"));
    }
    #[test]
    fn board_refresh_survives_missing_art_and_recovers_after_upload() {
        let s = store();
        let refresh = |text: &str, art: &str| {
            let board = json!({"kind":"list","label":"Work","items":[{"text":text,"art":art}]});
            s.put("test", "work", serde_json::from_value(board).unwrap()).unwrap();
            serde_json::to_value(&s.list("test")[0]).unwrap()["items"][0].clone()
        };
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(100, 100).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let upload = || s.uploads().put("test", "item", png.get_ref(), Some(60)).unwrap();
        let path = upload().path();
        let path = path.split('?').next().unwrap();
        assert!(s.uploads().delete("test", "item"));
        for text in ["starting", "running"] {
            let row = refresh(text, &format!("{path}?a={text}"));
            assert_eq!(row["text"], text);
            assert!(row["art"].is_null());
        }
        assert!(!s.warn_missing("test", path, now_ms()));
        assert!(s.warn_missing("test", path, now_ms() + 3_600_000));
        assert!(refresh("finishing", "@item")["art"].is_null());
        let restored = upload();
        assert_eq!(refresh("done", "@item")["art"], restored.path());
    }
    #[test]
    fn galleries_and_pictures_name_only_their_senders_own_uploads() {
        let s = store();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(300, 200, image::Rgb([1, 2, 3]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let lake = s.uploads().put("hermes", "lake", png.get_ref(), Some(60)).unwrap();
        let put = |source: &str, v: serde_json::Value| s.put(source, "w", serde_json::from_value(v).unwrap());
        let g = put(
            "hermes",
            json!({"kind":"gallery","label":"Photos","seconds":2,
            "pictures":[{"art":"@lake","caption":"Lake Dillon, 2019"}]}),
        )
        .unwrap();
        let wire = serde_json::to_value(&g).unwrap();
        assert_eq!(wire["kind"], "gallery");
        assert_eq!(wire["pictures"][0]["art"], lake.path());
        assert_eq!(wire["seconds"], 8);
        // the picture now lasts as long as the widget that shows it
        assert!(s.uploads().list("hermes")[0].expires_ms >= g.expires_ms);
        // another sender's picture, a missing one, or a link: refused
        assert!(put("claude", json!({"kind":"gallery","label":"P","pictures":[{"art":"@lake"}]})).is_err());
        assert!(put("hermes", json!({"kind":"gallery","label":"P","pictures":[{"art":"@nope"}]})).is_err());
        assert!(
            put("hermes", json!({"kind":"gallery","label":"P","pictures":[{"art":"https://x.example/a.jpg"}]}))
                .is_err()
        );
        assert!(put("hermes", json!({"kind":"gallery","label":"P","pictures":[]})).is_err());
        // a stat or a story may carry one too
        let st = put("hermes", json!({"kind":"stat","label":"Door","value":"Open","art":"@lake"})).unwrap();
        assert_eq!(serde_json::to_value(&st).unwrap()["art"], lake.path());
    }
    #[test]
    fn senders_cannot_claim_attention_tier() {
        assert!(
            serde_json::from_value::<Incoming>(json!({"kind":"stat","value":"5","label":"Test","tier":"attention"}))
                .is_err()
        );
        let n: Incoming =
            serde_json::from_value(json!({"kind":"stat","value":"5","label":"Test","tier":"activity"})).unwrap();
        assert!(matches!(n.tier, Some(Tier::Activity)));
    }
    #[test]
    fn countdown_validation_and_quota() {
        let s = store();
        for i in 0..4 {
            let n =
                serde_json::from_value(json!({"kind":"countdown","label":"Laundry","ends_ms":now_ms()+60000})).unwrap();
            assert!(s.put("test", &i.to_string(), n).is_ok());
        }
        let n = serde_json::from_value(json!({"kind":"stat","value":"5","label":"Extra"})).unwrap();
        assert!(s.put("test", "extra", n).is_err());
        assert!(serde_json::from_value::<Incoming>(json!({"kind":"html","value":"script"})).is_err());
        let _ = std::fs::remove_file(&s.path);
    }
}
