//! Saved, temporary layouts. Running one never writes the household widget preferences.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use crate::presence::Status;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::hub::Hub;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub brightness: f32,
    pub seconds: u64,
    /// Widget ID -> place: a corner, a shelf half (`shelf-left`/`shelf-right`), the whole shelf
    /// (`shelf`) or the `center`. A scene owns the places it names; urgent notes still outrank it.
    pub widgets: BTreeMap<String, String>,
}

pub fn scene_key(name: &str) -> Result<String, String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    if name.is_empty() || name.len() > 40 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b' ' || c == b'-')
    {
        return Err("Use a name of up to 40 letters, digits, spaces or dashes.".into());
    }
    Ok(name)
}

fn valid_id(id: &str) -> bool {
    let mut parts = id.split('/');
    let kind = parts.next();
    let keys: Vec<_> = parts.collect();
    matches!((kind, keys.len()), (Some("local"), 1) | (Some("sender"), 2))
        && keys.iter().all(|s| crate::widgets::valid_key(s))
}

/// Every place a scene may own, in the words configure_widget's slots normalize to.
pub const SLOTS: [&str; 8] = [
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
    "shelf-left",
    "shelf-right",
    "shelf",
    "center",
];

/// A place as she says it: full words, so the shelf never comes out as "shelf dash left".
fn said_slot(slot: &str) -> String {
    match slot {
        "shelf-left" => "left shelf".into(),
        "shelf-right" => "right shelf".into(),
        "shelf" => "whole shelf".into(),
        "center" => "center".into(),
        other => other.replace('-', " "),
    }
}

impl Scene {
    /// A new scene before anything is placed: full brightness for three minutes.
    pub fn blank() -> Self {
        Scene { brightness: 1.0, seconds: 180, widgets: BTreeMap::new() }
    }

    /// Put `id` in `slot`, moving out whatever was there and taking `id` from any other place.
    /// The whole shelf evicts the halves and a half evicts the whole shelf, since they are the
    /// same wood. An empty `id` clears the slot.
    pub fn place(&mut self, slot: &str, id: &str) -> Result<(), String> {
        if !SLOTS.contains(&slot) {
            return Err(format!("{slot} isn't a place: use a corner, shelf-left, shelf-right, shelf or center."));
        }
        self.widgets.retain(|widget, at| {
            widget != id
                && at != slot
                && match slot {
                    "shelf" => !at.starts_with("shelf"),
                    "shelf-left" | "shelf-right" => at != "shelf",
                    _ => true,
                }
        });
        if !id.is_empty() {
            self.widgets.insert(id.into(), slot.into());
        }
        Ok(())
    }

    /// One line for her to say: what goes where, how bright, how long.
    pub fn describe(&self) -> String {
        let placed: Vec<String> = SLOTS
            .iter()
            .filter_map(|slot| {
                let (id, _) = self.widgets.iter().find(|(_, at)| *at == *slot)?;
                Some(format!("{} {}", id.strip_prefix("local/").unwrap_or(id), said_slot(slot)))
            })
            .collect();
        let placed = if placed.is_empty() { "no placed widgets".into() } else { placed.join(", ") };
        format!("{placed}; {}% brightness for {} s", (self.brightness * 100.0).round(), self.seconds)
    }
}

/// The widgets placed on the mirror's fresh, visible report (the kiosk if there is one) --
/// corners, shelf and center -- as the phone's "copy current layout" reads them.
pub fn placed(status: &serde_json::Value) -> Result<BTreeMap<String, String>, String> {
    if status["probe_confirmed"] != true {
        return Err("The mirror hasn't reported its layout just now.".into());
    }
    let reports: Vec<_> = status["displays"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["fresh"] == true && d["report"]["visible"] == true && d["report"]["renderer_ok"] != false)
        .collect();
    let report = match reports.iter().find(|d| d["report"]["kiosk"] == true) {
        Some(d) => &d["report"],
        None if reports.len() == 1 => &reports[0]["report"],
        None => return Err("No single visible mirror layout to copy.".into()),
    };
    if matches!(report["scene"].as_str(), Some("off" | "widgets" | "widget_catalog" | "widget_layout")) {
        return Err("Nothing is placed to copy from that view.".into());
    }
    Ok(report["widgets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["preview"] != true && SLOTS.contains(&w["slot"].as_str().unwrap_or_default()))
        .filter_map(|w| Some((w["id"].as_str()?.to_string(), w["slot"].as_str()?.to_string())))
        .collect())
}

impl Scene {
    fn validate(&self) -> Result<(), String> {
        if !(0.08..=1.0).contains(&self.brightness) || !(5..=3600).contains(&self.seconds) {
            return Err("Brightness must be 0.08–1.0 and duration 5–3600 seconds.".into());
        }
        let mut used = BTreeSet::new();
        for (widget, slot) in &self.widgets {
            if !valid_id(widget)
                || !SLOTS.contains(&slot.as_str())
                || !used.insert(slot.as_str())
            {
                return Err("Each widget needs a valid ID and its own place: a corner, a shelf half, the whole shelf or the center.".into());
            }
        }
        if used.contains("shelf") && used.iter().any(|slot| slot.starts_with("shelf-")) {
            return Err("The whole shelf and the shelf halves can't share a scene.".into());
        }
        Ok(())
    }
}

struct Armed {
    name: String,
    until: Instant,
    wait_for_vacancy: bool,
}

struct Running {
    name: String,
    until: Instant,
}

#[derive(Clone)]
pub struct Scenes {
    file: Option<PathBuf>,
    armed: Arc<Mutex<Option<Armed>>>,
    records: Arc<Mutex<BTreeMap<String, Scene>>>,
    /// The scene the mirror is showing, kept until its hold ends; edits to it land live.
    running: Arc<Mutex<Option<Running>>>,
}

impl Default for Scenes {
    fn default() -> Self {
        let morning = Scene {
            brightness: 0.35,
            seconds: 180,
            widgets: BTreeMap::from([
                ("local/weather".into(), "bottom-left".into()),
                ("local/agenda".into(), "bottom-right".into()),
            ]),
        };
        Self {
            file: None,
            armed: Default::default(),
            records: Arc::new(Mutex::new(BTreeMap::from([("morning".into(), morning)]))),
            running: Default::default(),
        }
    }
}

impl Scenes {
    pub fn load(file: PathBuf) -> Self {
        let mut scenes = Self::default();
        match std::fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice::<BTreeMap<String, Scene>>(&bytes) {
                Ok(records)
                    if records
                        .iter()
                        .all(|(name, scene)| scene_key(name).as_ref() == Ok(name) && scene.validate().is_ok()) =>
                {
                    *scenes.records.lock().unwrap() = records;
                }
                _ => tracing::warn!("saved scenes: invalid file {}", file.display()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => tracing::warn!("saved scenes {}: {error}", file.display()),
        }
        scenes.file = Some(file);
        scenes
    }

    pub fn list(&self) -> BTreeMap<String, Scene> {
        self.records.lock().unwrap().clone()
    }

    pub fn save(&self, name: &str, scene: Scene) -> Result<(), String> {
        let name = scene_key(name)?;
        scene.validate()?;
        let file = self.file.as_ref().ok_or("Saved scenes are unavailable.")?;
        let mut records = self.records.lock().unwrap();
        let mut next = records.clone();
        if next.len() >= 24 && !next.contains_key(&name) {
            return Err("Glass can store up to 24 scenes.".into());
        }
        next.insert(name, scene);
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(tmp, file)).map_err(|e| e.to_string())?;
        *records = next;
        Ok(())
    }

    pub fn arm(&self, name: &str, hub: &Hub) -> Result<(), String> {
        let name = scene_key(name)?;
        if !self.records.lock().unwrap().contains_key(&name) {
            return Err("No saved scene with that name.".into());
        }
        let occupied = matches!(hub.presence.current(), Some((Status::Present, _)));
        *self.armed.lock().unwrap() =
            Some(Armed { name, until: Instant::now() + Duration::from_secs(2 * 3600), wait_for_vacancy: occupied });
        Ok(())
    }

    pub fn walk_up(&self, hub: &Hub, observation: Option<(Status, Duration)>, eligible: impl FnOnce() -> bool) {
        let mut armed = self.armed.lock().unwrap();
        let Some(scene) = armed.as_mut() else {
            return;
        };
        if Instant::now() >= scene.until {
            *armed = None;
            return;
        }
        match observation {
            Some((Status::Vacant, span)) if span >= Duration::from_secs(3) => {
                scene.wait_for_vacancy = false;
            }
            Some((Status::Present, span))
                if !scene.wait_for_vacancy && span >= Duration::from_secs(1) && eligible() =>
            {
                // Running the scene is an action, not a condition to be matched against. In the guard
                // clippy put it, a failed run reads as "pattern didn't match" and lands in `_` -- the
                // same place today, a different place the moment someone adds an arm above it.
                if self.run(&scene.name, hub).is_ok() {
                    tracing::info!("saved scene: {} on walk-up", scene.name);
                    *armed = None;
                }
            }
            _ => (),
        }
    }

    pub fn run(&self, name: &str, hub: &Hub) -> Result<String, String> {
        let name = scene_key(name)?;
        if hub.is_off() {
            return Err("Turn the screen on before running a saved scene.".into());
        }
        let scene = self.records.lock().unwrap().get(&name).cloned().ok_or("No saved scene with that name.")?;
        hub.send(json!({"t":"show","scene":"ambient","transient":true,"hold":scene.seconds,
            "preset":{"name":name,"brightness":scene.brightness,"widgets":scene.widgets}}));
        *self.running.lock().unwrap() =
            Some(Running { name: name.clone(), until: Instant::now() + Duration::from_secs(scene.seconds) });
        Ok(name)
    }

    /// Which saved scene the mirror is showing, if one is inside its hold. Scene edits
    /// while this is Some go to the scene and re-show it, so they land without a save step.
    pub fn running(&self) -> Option<String> {
        let mut running = self.running.lock().unwrap();
        match running.as_ref() {
            Some(scene) if Instant::now() < scene.until => Some(scene.name.clone()),
            _ => {
                *running = None;
                None
            }
        }
    }

    /// End the named preset only if it is still running.
    pub fn stop_named(&self, name: &str) -> bool {
        let Ok(name) = scene_key(name) else { return false };
        let mut running = self.running.lock().unwrap();
        if !running.as_ref().is_some_and(|scene| scene.name == name && Instant::now() < scene.until) {
            return false;
        }
        *running = None;
        true
    }

    /// The shown preset ended early (a stop); edits go back to being household ones.
    pub fn stop(&self) {
        *self.running.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placing_moves_widgets_between_places_and_copying_reads_the_kiosk() {
        let mut scene = Scene::blank();
        scene.place("top-left", "sender/glass/health").unwrap();
        scene.place("top-right", "local/weather").unwrap();
        // the same widget elsewhere moves; a taken place gives up its widget; an empty ID clears
        scene.place("bottom-left", "sender/glass/health").unwrap();
        scene.place("top-right", "local/agenda").unwrap();
        assert_eq!(
            scene.widgets,
            BTreeMap::from([
                ("sender/glass/health".into(), "bottom-left".into()),
                ("local/agenda".into(), "top-right".into())
            ])
        );
        scene.place("top-right", "").unwrap();
        assert!(scene.place("middle", "local/notes").is_err());
        assert_eq!(
            scene.describe(),
            "sender/glass/health bottom left; 100% brightness for 180 s"
        );

        // the shelf and the center are places too; the whole shelf evicts the halves (issue #101)
        scene.place("center", "sender/glass/debug").unwrap();
        scene.place("shelf-left", "local/notes").unwrap();
        scene.place("shelf-right", "sender/news/headlines").unwrap();
        assert_eq!(scene.describe(), "sender/glass/health bottom left, notes left shelf, sender/news/headlines right shelf, sender/glass/debug center; 100% brightness for 180 s");
        scene.place("shelf", "local/forecast").unwrap();
        assert_eq!(scene.widgets.len(), 3);
        assert_eq!(scene.widgets["local/forecast"], "shelf");
        scene.place("shelf-left", "local/notes").unwrap();
        assert!(!scene.widgets.values().any(|at| at == "shelf"));
        assert_eq!(scene.widgets["local/notes"], "shelf-left");

        let report = |kiosk: bool, scene: &str| {
            json!({"fresh":true,"report":{"kiosk":kiosk,"visible":true,"scene":scene,
            "widgets":[{"id":"sender/glass/health","slot":"top-left"},{"id":"local/weather","slot":"bottom-left"},
                       {"id":"sender/news/headlines","slot":"shelf"},{"id":"sender/glass/debug","slot":"center"},{"id":"local/notes","slot":"top-right","preview":true}]}})
        };
        let status = |displays: Vec<serde_json::Value>| json!({"probe_confirmed":true,"displays":displays});
        let found = placed(&status(vec![
            json!({"fresh":true,"report":{"kiosk":false,"visible":true,"scene":"ambient","widgets":[]}}),
            report(true, "now_playing"),
        ]))
        .unwrap();
        assert_eq!(
            found,
            BTreeMap::from([
                ("sender/glass/health".into(), "top-left".into()),
                ("local/weather".into(), "bottom-left".into()),
                ("sender/news/headlines".into(), "shelf".into()),
                ("sender/glass/debug".into(), "center".into())
            ])
        );
        assert!(placed(&status(vec![report(true, "widgets")])).is_err());
        assert!(placed(&json!({"probe_confirmed":false,"displays":[]})).is_err());
    }

    #[test]
    fn validation_rejects_double_booked_places_and_shelf_mixing() {
        let good = Scene {
            brightness: 0.5,
            seconds: 300,
            widgets: BTreeMap::from([
                ("local/weather".to_string(), "bottom-left".to_string()),
                ("sender/glass/health".to_string(), "shelf".to_string()),
                ("sender/glass/debug".to_string(), "center".to_string()),
            ]),
        };
        good.validate().unwrap();
        let halves = Scene {
            widgets: BTreeMap::from([
                ("local/weather".to_string(), "shelf".to_string()),
                ("local/notes".to_string(), "shelf-left".to_string()),
            ]),
            ..good.clone()
        };
        assert!(halves.validate().is_err());
        let shared = Scene {
            widgets: BTreeMap::from([
                ("local/weather".to_string(), "center".to_string()),
                ("local/notes".to_string(), "center".to_string()),
            ]),
            ..good.clone()
        };
        assert!(shared.validate().is_err());
        let unknown = Scene {
            widgets: BTreeMap::from([("local/weather".to_string(), "middle".to_string())]),
            ..good.clone()
        };
        assert!(unknown.validate().is_err());
    }

    #[test]
    fn armed_scene_waits_for_departure_and_only_fires_once_when_eligible() {
        let hub = Hub::new();
        let store = Scenes::default();
        hub.presence.record(Status::Present);
        store.arm("morning", &hub).unwrap();
        let mut feed = hub.subscribe();
        let present = Some((Status::Present, Duration::from_secs(1)));
        store.walk_up(&hub, present, || true);
        assert!(feed.try_recv().is_err());
        store.walk_up(&hub, Some((Status::Vacant, Duration::from_secs(3))), || false);
        store.walk_up(&hub, present, || false);
        assert!(feed.try_recv().is_err());
        store.walk_up(&hub, present, || true);
        assert!(feed.try_recv().is_ok());
        store.walk_up(&hub, present, || true);
        assert!(feed.try_recv().is_err());
    }

    #[test]
    fn saving_survives_reload_and_running_does_not_replace_the_stage() {
        let hub = Hub::new();
        let file = std::env::temp_dir().join(format!("glass-scenes-{}.json", std::process::id()));
        let store = Scenes::load(file.clone());
        let morning = store.list().remove("morning").unwrap();
        store.save("Dim reading", morning).unwrap();
        let store = Scenes::load(file.clone());
        hub.send(json!({"t":"show","scene":"weather_week"}));
        let mut feed = hub.subscribe();
        assert_eq!(store.run("DIM Reading", &hub).unwrap(), "dim reading");
        let crate::hub::Frame::Text(text) = feed.try_recv().unwrap() else { panic!("expected a scene") };
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["preset"]["name"], "dim reading");
        assert_eq!(hub.shown_scene().as_deref(), Some("weather_week"));
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn running_tracks_the_shown_scene_until_its_hold_ends() {
        let hub = Hub::new();
        let store = Scenes::default();
        assert_eq!(store.running(), None);
        store.run("morning", &hub).unwrap();
        assert_eq!(store.running().as_deref(), Some("morning"));
        // stopping early ends it; a hold that has passed reads as not running
        store.stop();
        assert_eq!(store.running(), None);
        store.run("morning", &hub).unwrap();
        store.running.lock().unwrap().as_mut().unwrap().until = Instant::now();
        assert_eq!(store.running(), None);
    }

    #[test]
    fn stopping_a_named_scene_leaves_other_scenes_running() {
        let hub = Hub::new();
        let store = Scenes::default();
        store.run("morning", &hub).unwrap();
        assert!(!store.stop_named("technical"));
        assert_eq!(store.running().as_deref(), Some("morning"));
        assert!(store.stop_named("Morning"));
        assert!(store.running().is_none());
    }

    #[test]
    fn dismissing_or_powering_off_ends_the_shown_scene() {
        // a closed scene must not leave edits routing into the scene (issue #14)
        let mut hub = Hub::new();
        let store = Scenes::default();
        hub.scenes = store.clone();
        store.run("morning", &hub).unwrap();
        hub.send(json!({"t": "dismiss_screen"}));
        assert_eq!(store.running(), None);
        store.run("morning", &hub).unwrap();
        hub.state("off");
        assert_eq!(store.running(), None);
        // a persistent full-screen view covers the preset too, as it does on the page
        hub.state("on");
        store.run("morning", &hub).unwrap();
        hub.send(json!({"t": "show", "scene": "weather"}));
        assert_eq!(store.running(), None);
    }
}
