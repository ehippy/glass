//! Holiday looks for the swarm: which holiday it is, and whether the mirror dresses up for it.
//!
//! The page draws each look (page/holiday.js) with a slice of its own particles; glassd only says
//! which one is up, as the sticky `{"t":"holiday","look":...}` message (null for none). The setting
//! is `auto` (each look in its season), `off`, or a look's name to keep it up whatever the date,
//! saved beside the saved scenes as holiday-mode.txt. Birthdays come from `[holiday] birthdays` (a
//! household's own glassd.toml) and outrank the season; the message then carries who it is.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::json;

use crate::hub::Hub;

/// The looks the page has, by name, as she says them.
pub const LOOKS: &[(&str, &str)] = &[
    ("christmas", "Christmas"),
    ("newyear", "New Year's"),
    ("valentines", "Valentine's Day"),
    ("piday", "Pi Day"),
    ("maythe4th", "May the Fourth"),
    ("july4", "Fourth of July"),
    ("halloween", "Halloween"),
    ("thanksgiving", "Thanksgiving"),
    ("birthday", "birthday"),
];

static HOLIDAY: OnceLock<Holiday> = OnceLock::new();

pub struct Holiday {
    mode: Mutex<String>,
    file: PathBuf,
    hub: Mutex<Option<Hub>>,
    sent: Mutex<Option<Up>>,
    birthdays: Vec<(String, i8, i8)>,
}

/// What's up: the look, and whose birthday it is.
type Up = (Option<&'static str>, Option<String>);

pub fn get() -> Option<&'static Holiday> {
    HOLIDAY.get()
}

/// Reads the saved setting; the plugin is installed only on a mirror that has it.
pub fn init(file: PathBuf, cfg: &crate::config::Holiday) -> &'static Holiday {
    HOLIDAY.get_or_init(|| {
        let mode = std::fs::read_to_string(&file).map(|s| s.trim().to_lowercase()).unwrap_or_default();
        let mode = if valid(&mode) { mode } else { "auto".into() };
        Holiday { mode: Mutex::new(mode), file, hub: Mutex::new(None), sent: Mutex::new(None), birthdays: birthdays(cfg) }
    })
}

/// Name, month and day of each birthday whose "MM-DD" date reads as one.
fn birthdays(cfg: &crate::config::Holiday) -> Vec<(String, i8, i8)> {
    cfg.birthdays
        .iter()
        .filter_map(|b| {
            let day = b.date.split_once('-').and_then(|(m, d)| Some((m.parse().ok()?, d.parse().ok()?)));
            // 2024 had a February 29
            let day = day.filter(|&(m, d)| jiff::civil::Date::new(2024, m, d).is_ok());
            if day.is_none() {
                tracing::warn!("holiday: a birthday's date isn't MM-DD: {:?}", b.date);
            }
            day.map(|(m, d)| (b.name.trim().to_string(), m, d))
        })
        .collect()
}

/// Whose birthday `date` is, "Ada & Sam" when it's two people's. A February 29 one is kept on the
/// 28th in the years without one.
fn celebrating(birthdays: &[(String, i8, i8)], date: jiff::civil::Date) -> Option<String> {
    let names: Vec<&str> = birthdays
        .iter()
        .filter(|(_, m, d)| {
            let d = if (*m, *d) == (2, 29) && !date.in_leap_year() { 28 } else { *d };
            (*m, d) == (date.month(), date.day())
        })
        .map(|(name, ..)| name.as_str())
        .collect();
    (!names.is_empty()).then(|| names.join(" & "))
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

/// The look whose season `date` is in. Halloween gets its last week and Thanksgiving (the fourth
/// Thursday of November) the days from its Monday; Christmas runs from the day after to the 30th,
/// then New Year's takes its eve and day. The rest are one day each.
pub fn season(date: jiff::civil::Date) -> Option<&'static str> {
    let (m, d) = (date.month(), date.day());
    let nov1 = jiff::civil::date(date.year(), 11, 1);
    let thursday = 1 + (3 - nov1.weekday().to_monday_zero_offset() + 7) % 7 + 21;
    match (m, d) {
        (12, 31) | (1, 1) => Some("newyear"),
        (2, 14) => Some("valentines"),
        (3, 14) => Some("piday"),
        (5, 4) => Some("maythe4th"),
        (7, 4) => Some("july4"),
        (10, 25..) => Some("halloween"),
        (11, d) if d > thursday => Some("christmas"),
        (11, d) if d >= thursday - 3 => Some("thanksgiving"),
        (12, _) => Some("christmas"),
        _ => None,
    }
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
            "auto" if self.whose().is_some() => Some("birthday"),
            "auto" => season(today()),
            name => look(name),
        }
    }

    /// Whose birthday it is today.
    fn whose(&self) -> Option<String> {
        celebrating(&self.birthdays, today())
    }

    /// `auto`, `off`, or a look's name (or `on`: this season's look, else the first one).
    pub fn set(&self, mode: &str) -> Result<(), String> {
        let mode = mode.trim().to_lowercase();
        let mode = if mode == "on" {
            let todays = self.whose().map(|_| "birthday").or_else(|| season(today()));
            todays.unwrap_or(LOOKS[0].0).to_string()
        } else { mode };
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
        let look = self.current();
        let now: Up = (look, self.whose().filter(|_| look == Some("birthday")));
        let mut sent = self.sent.lock().unwrap();
        if sent.as_ref() == Some(&now) {
            return;
        }
        if let Some(hub) = self.hub.lock().unwrap().as_ref() {
            hub.send(json!({"t":"holiday", "look":now.0, "name":now.1}));
            *sent = Some(now);
        }
    }

    /// Follows the calendar: a look goes up and comes down with its season.
    pub fn run(&'static self, hub: Hub) {
        *self.hub.lock().unwrap() = Some(hub);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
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
    fn each_look_has_its_season() {
        // Thanksgiving 2026 is November 26
        assert_eq!(season(date(2026, 11, 22)), None);
        assert_eq!(season(date(2026, 11, 23)), Some("thanksgiving"));
        assert_eq!(season(date(2026, 11, 26)), Some("thanksgiving"));
        assert_eq!(season(date(2026, 11, 27)), Some("christmas"));
        assert_eq!(season(date(2026, 12, 25)), Some("christmas"));
        assert_eq!(season(date(2026, 12, 30)), Some("christmas"));
        assert_eq!(season(date(2026, 12, 31)), Some("newyear"));
        assert_eq!(season(date(2027, 1, 1)), Some("newyear"));
        assert_eq!(season(date(2027, 1, 2)), None);
        // Thanksgiving 2027 is November 25
        assert_eq!(season(date(2027, 11, 25)), Some("thanksgiving"));
        assert_eq!(season(date(2027, 11, 26)), Some("christmas"));
        for (m, d, look) in [(2, 14, "valentines"), (3, 14, "piday"), (5, 4, "maythe4th"), (7, 4, "july4")] {
            assert_eq!(season(date(2027, m, d)), Some(look));
            assert_eq!(season(date(2027, m, d - 1)), None);
            assert_eq!(season(date(2027, m, d + 1)), None);
        }
        assert_eq!(season(date(2027, 10, 24)), None);
        assert_eq!(season(date(2027, 10, 25)), Some("halloween"));
        assert_eq!(season(date(2027, 10, 31)), Some("halloween"));
        assert_eq!(season(date(2027, 11, 1)), None);
    }

    #[test]
    fn birthdays_are_the_households_and_bad_dates_are_skipped() {
        let cfg: crate::config::Holiday = toml::from_str(
            r#"birthdays = [{name = "Ada", date = "12-10"}, {name = "Sam", date = "12-10"},
                            {name = "Leap", date = "02-29"}, {name = "No", date = "13-40"}]"#,
        )
        .unwrap();
        let b = birthdays(&cfg);
        assert_eq!(b.len(), 3);
        assert_eq!(celebrating(&b, date(2026, 12, 10)).as_deref(), Some("Ada & Sam"));
        assert_eq!(celebrating(&b, date(2026, 12, 11)), None);
        assert_eq!(celebrating(&b, date(2027, 2, 28)).as_deref(), Some("Leap"));
        assert_eq!(celebrating(&b, date(2028, 2, 28)), None);
        assert_eq!(celebrating(&b, date(2028, 2, 29)).as_deref(), Some("Leap"));
    }

    #[test]
    fn the_setting_is_auto_off_or_a_look() {
        assert!(valid("auto") && valid("off") && valid("christmas"));
        assert!(valid("halloween") && !valid("easter") && !valid(""));
        assert_eq!(look("Christmas"), Some("christmas"));
        assert_eq!(look("new year's"), Some("newyear"));
    }
}
