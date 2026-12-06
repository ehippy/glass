//! Household ownership of the resting center, independent of sender widgets.
use crate::hub::Hub;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Preference {
    pub mode: String,
    pub scenes: Vec<String>,
    pub seconds: u32,
}
impl Default for Preference {
    fn default() -> Self {
        Self { mode: "auto".into(), scenes: vec!["now_playing".into(), "ambient".into()], seconds: 30 }
    }
}
impl Preference {
    pub fn validate(&self) -> Result<(), String> {
        if !["auto", "pinned", "rotation"].contains(&self.mode.as_str()) {
            return Err("mode must be auto, pinned or rotation".into());
        }
        if !(15..=3600).contains(&self.seconds) {
            return Err("seconds must be 15–3600".into());
        }
        if self.mode != "auto"
            && (self.scenes.is_empty()
                || self.scenes.len() > 5
                || self
                    .scenes
                    .iter()
                    .any(|s| !["ambient", "clock", "now_playing", "weather", "notes"].contains(&s.as_str())))
        {
            return Err("choose 1–5 center scenes: ambient, clock, now_playing, weather, notes".into());
        }
        if self.mode == "pinned" && self.scenes.len() != 1 {
            return Err("pinned mode needs exactly one scene".into());
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct Center {
    value: Arc<Mutex<Preference>>,
    path: PathBuf,
    hub: Hub,
}
impl Center {
    pub fn new(path: PathBuf, hub: Hub) -> Self {
        let value = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Preference>(&b).ok())
            .map(|mut v| {
                v.scenes.retain(|scene| scene != "agents");
                v
            })
            .filter(|v| v.validate().is_ok())
            .unwrap_or_default();
        let this = Self { value: Arc::new(Mutex::new(value)), path, hub };
        this.publish();
        this
    }
    pub fn get(&self) -> Preference {
        self.value.lock().unwrap().clone()
    }
    pub fn set(&self, mut next: Preference) -> Result<Preference, String> {
        next.validate()?;
        if next.mode == "auto" {
            next.scenes = Preference::default().scenes;
        }
        let mut current = self.value.lock().unwrap();
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?)
            .map_err(|e| format!("could not save center: {e}"))?;
        std::fs::rename(tmp, &self.path).map_err(|e| format!("could not save center: {e}"))?;
        *current = next.clone();
        drop(current);
        self.publish();
        Ok(next)
    }
    fn publish(&self) {
        let p = self.get();
        self.hub.send(
            json!({"t":"center","mode":p.mode,"scenes":p.scenes,"seconds":p.seconds,"rotate":p.mode=="rotation"}),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_replays_and_rejects_invalid_without_changing_preference() {
        let path =
            std::env::temp_dir().join(format!("glass-center-{}-{}.json", std::process::id(), crate::clock::now_ms()));
        let hub = Hub::new();
        let c = Center::new(path.clone(), hub.clone());
        assert_eq!(c.get().mode, "auto");
        let p = Preference { mode: "pinned".into(), scenes: vec!["now_playing".into()], seconds: 30 };
        c.set(p.clone()).unwrap();
        assert_eq!(Center::new(path.clone(), Hub::new()).get(), p);
        assert!(hub.snapshot().iter().any(|s| s.contains("\"t\":\"center\"")));
        assert!(c.set(Preference { mode: "rotation".into(), scenes: vec!["off".into()], seconds: 1 }).is_err());
        assert_eq!(c.get(), p);
        std::fs::remove_file(path).unwrap();
    }
}
