//! Countdown timers, kept locally so they work with no network at all.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub struct Timer {
    pub label: String,
    pub ends: Instant,
    pub total: Duration,
}

#[derive(Default)]
pub struct Timers {
    list: Vec<Timer>,
}

impl Timers {
    /// Adds a timer; a blank label becomes "timer". Returns its label.
    pub fn add(&mut self, secs: f64, label: &str) -> String {
        let label = match label.trim() {
            "" => "timer".to_string(),
            l => l.to_lowercase(),
        };
        let total = Duration::from_secs_f64(secs.max(1.0));
        self.list.push(Timer { label: label.clone(), ends: Instant::now() + total, total });
        self.list.sort_by_key(|t| t.ends);
        label
    }

    /// Cancels timers whose label contains `label`, or all of them. Returns how many.
    pub fn cancel(&mut self, label: Option<&str>) -> usize {
        let before = self.list.len();
        match label.map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty() && l != "all") {
            Some(l) => self.list.retain(|t| !t.label.contains(&l)),
            None => self.list.clear(),
        }
        before - self.list.len()
    }

    /// Removes and returns timers that have run out.
    pub fn take_due(&mut self) -> Vec<Timer> {
        let now = Instant::now();
        let (due, keep) = std::mem::take(&mut self.list).into_iter().partition(|t| t.ends <= now);
        self.list = keep;
        due
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// For the model and for "how much time is left".
    pub fn summary(&self) -> String {
        if self.list.is_empty() {
            return "No timers are running.".into();
        }
        let now = Instant::now();
        let s = self
            .list
            .iter()
            .map(|t| {
                format!(
                    "{} has {} left",
                    label_phrase(&t.label),
                    spoken_duration(t.ends.saturating_duration_since(now))
                )
            })
            .collect::<Vec<_>>()
            .join(", and ");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() + "."
    }

    /// Page message with every running timer; the page counts down on its own.
    pub fn display(&self) -> Value {
        // absolute wall-clock end times, so a page that connects later still counts down right
        let now = Instant::now();
        let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let timers: Vec<Value> = self
            .list
            .iter()
            .map(|t| {
                let ends = wall + t.ends.saturating_duration_since(now);
                json!({"label": t.label, "ends_ms": ends.as_millis() as u64, "total_ms": t.total.as_millis() as u64})
            })
            .collect();
        json!({"t": "timers", "timers": timers})
    }
}

/// "the pasta timer", or just "the timer".
pub fn label_phrase(label: &str) -> String {
    if label == "timer" { "the timer".into() } else { format!("the {label} timer") }
}

pub fn spoken_duration(d: Duration) -> String {
    let s = d.as_secs_f64().round() as u64;
    let (h, m, sec) = (s / 3600, s / 60 % 60, s % 60);
    let unit = |n: u64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(unit(h, "hour"));
    }
    if m > 0 {
        parts.push(unit(m, "minute"));
    }
    if sec > 0 && h == 0 && m < 10 {
        parts.push(unit(sec, "second"));
    }
    if parts.is_empty() { "no time".into() } else { parts.join(" and ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(spoken_duration(Duration::from_secs(90)), "1 minute and 30 seconds");
        assert_eq!(spoken_duration(Duration::from_secs(3720)), "1 hour and 2 minutes");
        assert_eq!(spoken_duration(Duration::from_secs(600)), "10 minutes");
    }

    #[test]
    fn cancel_by_label_or_all() {
        let mut t = Timers::default();
        t.add(60.0, "Pasta");
        t.add(120.0, "");
        assert_eq!(t.cancel(Some("pasta")), 1);
        assert_eq!(t.cancel(None), 1);
        assert!(t.is_empty());
    }
}

/// Reads "set a timer for 10 minutes", "started two minutes timer", "pasta timer for twelve
/// minutes", "timer for an hour and a half": (seconds, label). None unless it's clearly asking
/// for a new timer with a duration, so cancelling, checking and anything vague go elsewhere.
pub fn parse_request(said: &[String]) -> Option<(f64, String)> {
    let has = |w: &str| said.iter().any(|s| s == w);
    if !(has("timer") || has("countdown")) {
        return None;
    }
    const NOT_NEW: [&str; 12] =
        ["cancel", "stop", "delete", "remove", "clear", "left", "long", "much", "status", "check", "don't", "how"];
    if NOT_NEW.iter().any(|w| has(w)) {
        return None;
    }
    let mut secs = 0.0;
    let mut pending: Option<f64> = None; // a number waiting for its unit
    let mut last_unit = 0.0;
    let mut i = 0;
    while i < said.len() {
        let w = said[i].as_str();
        if w == "half"
            && said.get(i + 1).is_some_and(|a| a == "an" || a == "a")
            && said.get(i + 2).and_then(|u| unit(u)).is_some()
        {
            // "half an hour": the whole phrase
            secs += unit(&said[i + 2]).unwrap() / 2.0;
            i += 3;
            continue;
        }
        if w == "half" && last_unit > 0.0 {
            // "an hour and a half"
            secs += last_unit / 2.0;
            pending = None;
        } else if let Some(n) = number(w) {
            // "twenty five" adds up
            let tens = pending.filter(|p| *p >= 20.0 && *p % 10.0 == 0.0 && n < 10.0);
            pending = Some(tens.map_or(n, |t| t + n));
        } else if let Some(u) = unit(w) {
            if let Some(n) = pending.take() {
                secs += n * u;
                last_unit = u;
            }
        } else if w != "and" {
            pending = None;
        }
        i += 1;
    }
    if secs < 1.0 {
        return None;
    }
    // the label is what's named next to "timer": "a pasta timer", "timer for the pasta"
    const FILLER: [&str; 14] = [
        "a", "an", "the", "my", "set", "start", "started", "starting", "put", "make", "new", "minute", "second", "hour",
    ];
    let at = said.iter().position(|w| w == "timer" || w == "countdown")?;
    let before = at
        .checked_sub(1)
        .map(|i| &said[i])
        .filter(|w| !FILLER.contains(&w.as_str()) && number(w).is_none() && unit(w).is_none());
    let after = said
        .iter()
        .enumerate()
        .skip(at + 1)
        .filter(|(i, w)| w.as_str() == "for" && !said.get(i + 1).is_some_and(|n| number(n).is_some() || n == "half"))
        .find_map(|(i, _)| {
            said.get(i + 1..).map(|rest| {
                rest.iter().filter(|w| !FILLER.contains(&w.as_str())).take(3).cloned().collect::<Vec<_>>().join(" ")
            })
        })
        .filter(|l| !l.is_empty());
    let label = before.cloned().or(after).unwrap_or_default();
    Some((secs, label))
}

fn unit(w: &str) -> Option<f64> {
    match w {
        "second" | "seconds" | "sec" | "secs" => Some(1.0),
        "minute" | "minutes" | "min" | "mins" => Some(60.0),
        "hour" | "hours" | "hr" | "hrs" => Some(3600.0),
        _ => None,
    }
}

pub fn number(w: &str) -> Option<f64> {
    if let Ok(n) = w.parse::<f64>() {
        return Some(n);
    }
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    if let Some(n) = ONES.iter().position(|o| *o == w) {
        return Some(n as f64);
    }
    if let Some(n) = TENS.iter().position(|t| *t == w) {
        return Some((n as f64 + 2.0) * 10.0);
    }
    match w {
        "a" | "an" => Some(1.0),
        "couple" => Some(2.0),
        _ => None,
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    fn p(text: &str) -> Option<(f64, String)> {
        let said: Vec<String> = text
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        parse_request(&said)
    }

    #[test]
    fn durations_and_labels() {
        assert_eq!(p("started two minutes timer"), Some((120.0, String::new())));
        assert_eq!(p("started timer for one minute"), Some((60.0, String::new())));
        assert_eq!(p("set a timer for 10 minutes"), Some((600.0, String::new())));
        assert_eq!(p("set a pasta timer for twelve minutes"), Some((720.0, "pasta".into())));
        assert_eq!(p("timer for 25 minutes for the laundry"), Some((1500.0, "laundry".into())));
        assert_eq!(p("set a timer for twenty five minutes"), Some((1500.0, String::new())));
        assert_eq!(p("timer for an hour and a half"), Some((5400.0, String::new())));
        assert_eq!(p("set a timer for half an hour"), Some((1800.0, String::new())));
        assert_eq!(p("a timer for 1 minute 30 seconds"), Some((90.0, String::new())));
        assert_eq!(p("set a 90 second timer"), Some((90.0, String::new())));
    }

    #[test]
    fn everything_else_is_left_alone() {
        for text in [
            "cancel the timer",
            "how long is left on the timer",
            "set a timer",
            "what timers do I have",
            "don't set a timer for 5 minutes",
            "the timer was great",
            "remind me in five minutes",
        ] {
            assert_eq!(p(text), None, "{text}");
        }
    }
}
