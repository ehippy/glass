//! Holiday looks for the swarm: which holiday it is, and whether the mirror dresses up for it.
//!
//! The page draws each look (page/holiday.js) with a slice of its own particles; glassd only says
//! which one is up, as the sticky `{"t":"holiday","look":...}` message (null for none). The setting
//! is `auto` (each look in its season), `off`, or a look's name to keep it up whatever the date,
//! saved beside the saved scenes as holiday-mode.txt.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::json;

use crate::hub::Hub;

/// The looks the page has, by name, as she says them.
pub const LOOKS: &[(&str, &str)] = &[("christmas", "Christmas")];

static HOLIDAY: OnceLock<Holiday> = OnceLock::new();

pub struct Holiday {
    mode: Mutex<String>,
    file: PathBuf,
    hub: Mutex<Option<Hub>>,
    sent: Mutex<Option<Option<&'static str>>>,
}

pub fn get() -> Option<&'static Holiday> {
    HOLIDAY.get()
}

/// Reads the saved setting; the plugin is installed only on a mirror that has it.
pub fn init(file: PathBuf) -> &'static Holiday {
    HOLIDAY.get_or_init(|| {
        let mode = std::fs::read_to_string(&file).map(|s| s.trim().to_lowercase()).unwrap_or_default();
        let mode = if valid(&mode) { mode } else { "auto".into() };
        Holiday { mode: Mutex::new(mode), file, hub: Mutex::new(None), sent: Mutex::new(None) }
    })
}

fn valid(mode: &str) -> bool {
    mode == "auto" || mode == "off" || look(mode).is_some()
}

fn look(name: &str) -> Option<&'static str> {
    LOOKS.iter().find(|(id, said)| *id == name || said.eq_ignore_ascii_case(name)).map(|(id, _)| *id)
}

pub fn spoken(id: &str) -> &'static str {
    LOOKS.iter().find(|(i, _)| *i == id).map(|(_, said)| *said).unwrap_or("holiday")
}

/// The look whose season `date` is in: Christmas from the day after Thanksgiving (the fourth
/// Thursday of November) through New Year's Day.
pub fn season(date: jiff::civil::Date) -> Option<&'static str> {
    let (m, d) = (date.month(), date.day());
    let nov1 = jiff::civil::date(date.year(), 11, 1);
    let thursday = 1 + (3 - nov1.weekday().to_monday_zero_offset() + 7) % 7 + 21;
    if (m == 11 && d > thursday) || m == 12 || (m == 1 && d == 1) {
        return Some("christmas");
    }
    None
}

fn today() -> jiff::civil::Date {
    jiff::Zoned::now().date()
}

impl Holiday {
    pub fn mode(&self) -> String {
        self.mode.lock().unwrap().clone()
    }

    /// The look that's up now.
    pub fn current(&self) -> Option<&'static str> {
        match self.mode().as_str() {
            "off" => None,
            "auto" => season(today()),
            name => look(name),
        }
    }

    /// `auto`, `off`, or a look's name (or `on`: this season's look, else the first one).
    pub fn set(&self, mode: &str) -> Result<(), String> {
        let mode = mode.trim().to_lowercase();
        let mode = if mode == "on" { season(today()).unwrap_or(LOOKS[0].0).to_string() } else { mode };
        let mode = look(&mode).map(str::to_string).unwrap_or(mode);
        if !valid(&mode) {
            return Err(format!("Holiday mode is auto, off, or one of: {}.", LOOKS.iter().map(|l| l.0).collect::<Vec<_>>().join(", ")));
        }
        let temp = self.file.with_extension("tmp");
        std::fs::write(&temp, &mode)
            .and_then(|_| std::fs::rename(&temp, &self.file))
            .map_err(|e| format!("Couldn't save holiday mode: {e}"))?;
        *self.mode.lock().unwrap() = mode;
        self.refresh();
        Ok(())
    }

    /// Tells the page the look that's up, if that changed (or it was never told).
    pub fn refresh(&self) {
        let now = self.current();
        let mut sent = self.sent.lock().unwrap();
        if *sent == Some(now) {
            return;
        }
        if let Some(hub) = self.hub.lock().unwrap().as_ref() {
            hub.send(json!({"t":"holiday", "look":now}));
            *sent = Some(now);
        }
    }

    /// Follows the calendar: a look goes up and comes down with its season.
    pub fn run(&'static self, hub: Hub) {
        *self.hub.lock().unwrap() = Some(hub);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
            loop {
                tick.tick().await;
                self.refresh();
            }
        });
    }

    /// What she says about it.
    pub fn describe(&self) -> String {
        match (self.mode().as_str(), self.current()) {
            ("off", _) => "Holiday mode is off.".into(),
            ("auto", Some(look)) => format!("Holiday mode is automatic, and the {} look is up.", spoken(look)),
            ("auto", None) => "Holiday mode is automatic: no holiday look is in season right now.".into(),
            (_, Some(look)) => format!("Holiday mode is on: the {} look stays up.", spoken(look)),
            _ => "Holiday mode is off.".into(),
        }
    }

    pub fn settings(&self) -> serde_json::Value {
        json!({"mode": self.mode(), "current": self.current(),
               "looks": LOOKS.iter().map(|(id, said)| json!({"id": id, "name": said})).collect::<Vec<_>>()})
    }
}

/// The holiday tool: on, off, auto (follow the calendar), or now.
pub async fn act(action: &str, look_named: Option<&str>) -> String {
    let Some(h) = get() else { return "error: holiday looks aren't installed on this mirror".into() };
    let mode = match action {
        "now" => return h.describe(),
        "off" => "off".to_string(),
        "auto" => "auto".to_string(),
        _ => match look_named.filter(|l| !l.trim().is_empty()) {
            Some(name) => match look(&name.trim().to_lowercase()) {
                Some(id) => id.to_string(),
                None => return format!("error: there's no {name} look yet; the looks are {}", LOOKS.iter().map(|l| l.1).collect::<Vec<_>>().join(", ")),
            },
            None => "on".to_string(),
        },
    };
    match h.set(&mode) {
        Ok(()) => h.describe(),
        Err(e) => format!("error: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn christmas_runs_from_after_thanksgiving_through_new_years_day() {
        // Thanksgiving 2026 is November 26
        assert_eq!(season(date(2026, 11, 26)), None);
        assert_eq!(season(date(2026, 11, 27)), Some("christmas"));
        assert_eq!(season(date(2026, 12, 25)), Some("christmas"));
        assert_eq!(season(date(2027, 1, 1)), Some("christmas"));
        assert_eq!(season(date(2027, 1, 2)), None);
        // Thanksgiving 2027 is November 25
        assert_eq!(season(date(2027, 11, 26)), Some("christmas"));
        assert_eq!(season(date(2027, 7, 4)), None);
    }

    #[test]
    fn the_setting_is_auto_off_or_a_look() {
        assert!(valid("auto") && valid("off") && valid("christmas"));
        assert!(!valid("halloween") && !valid(""));
        assert_eq!(look("Christmas"), Some("christmas"));
    }
}
