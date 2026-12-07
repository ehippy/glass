//! Current conditions and a seven-day forecast from Open-Meteo (free, no key).

use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};

use crate::config;

#[derive(Default)]
pub struct Day {
    pub hi: f64,
    pub lo: f64,
    pub code: u64,
    pub rain: f64,
    /// Local "HH:MM", when known.
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
}

pub struct Hour {
    /// "3 PM"
    pub label: String,
    pub temp: f64,
    pub code: u64,
    pub is_day: bool,
}

pub struct Report {
    pub temp: f64,
    pub feels: f64,
    pub code: u64,
    pub is_day: bool,
    pub wind: f64,
    /// Where the wind comes from, degrees clockwise from north.
    pub wind_dir: f64,
    /// Every second hour from the next one, for the next 12 hours.
    pub hours: Vec<Hour>,
    pub today: Day,
    pub tomorrow: Day,
    pub week: Vec<Value>,
}

pub async fn fetch(cfg: &config::Weather) -> anyhow::Result<Report> {
    let unit = if cfg.fahrenheit { "fahrenheit" } else { "celsius" };
    let speed = if cfg.fahrenheit { "mph" } else { "kmh" };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
         &current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,wind_direction_10m,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset\
         &hourly=temperature_2m,weather_code,is_day&forecast_hours=13\
         &temperature_unit={unit}&wind_speed_unit={speed}&timezone=auto&forecast_days=7",
        cfg.latitude, cfg.longitude
    );
    let v: Value = reqwest::Client::new()
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .context("reaching open-meteo")?
        .error_for_status()?
        .json()
        .await?;
    let c = &v["current"];
    let d = &v["daily"];
    let day = |i: usize| Day {
        hi: d["temperature_2m_max"][i].as_f64().unwrap_or(f64::NAN),
        lo: d["temperature_2m_min"][i].as_f64().unwrap_or(f64::NAN),
        code: d["weather_code"][i].as_u64().unwrap_or(0),
        rain: d["precipitation_probability_max"][i].as_f64().unwrap_or(0.0),
        // "2026-11-05T06:38" -> "06:38"
        sunrise: d["sunrise"][i].as_str().and_then(|t| t.get(11..16)).map(String::from),
        sunset: d["sunset"][i].as_str().and_then(|t| t.get(11..16)).map(String::from),
    };
    Ok(Report {
        temp: c["temperature_2m"].as_f64().context("no current temperature")?,
        feels: c["apparent_temperature"].as_f64().unwrap_or(f64::NAN),
        code: c["weather_code"].as_u64().unwrap_or(0),
        is_day: c["is_day"].as_u64() == Some(1),
        wind: c["wind_speed_10m"].as_f64().unwrap_or(0.0),
        wind_dir: c["wind_direction_10m"].as_f64().unwrap_or(0.0),
        hours: hours(&v["hourly"]),
        today: day(0),
        tomorrow: day(1),
        week: week(d),
    })
}

fn week(days: &Value) -> Vec<Value> {
    days["time"].as_array().into_iter().flatten().take(7).enumerate().filter_map(|(i,date)| {
        let date: chrono::NaiveDate = date.as_str()?.parse().ok()?;
        let hi = days["temperature_2m_max"][i].as_f64()?.round();
        let lo = days["temperature_2m_min"][i].as_f64()?.round();
        let (condition, icon) = describe(days["weather_code"][i].as_u64()?, true);
        let label = match i { 0 => "Today".into(), 1 => "Tomorrow".into(), _ => date.format("%a").to_string() };
        Some(json!({"day":label, "date":date.to_string(), "hi":hi, "lo":lo,
            "condition":condition, "icon":icon, "precip":days["precipitation_probability_max"][i].as_f64().map(f64::round)}))
    }).collect()
}

/// The hourly series (local times, starting this hour), every second hour after this one.
fn hours(h: &Value) -> Vec<Hour> {
    let times = h["time"].as_array().cloned().unwrap_or_default();
    (2..times.len())
        .step_by(2)
        .take(6)
        .filter_map(|i| {
            let hour: u32 = times[i].as_str()?.get(11..13)?.parse().ok()?;
            let label = format!(
                "{} {}",
                if hour.is_multiple_of(12) { 12 } else { hour % 12 },
                if hour < 12 { "AM" } else { "PM" }
            );
            Some(Hour {
                label,
                temp: h["temperature_2m"][i].as_f64()?,
                code: h["weather_code"][i].as_u64().unwrap_or(0),
                is_day: h["is_day"][i].as_u64() == Some(1),
            })
        })
        .collect()
}

/// WMO weather code -> (words, page icon).
pub fn describe(code: u64, is_day: bool) -> (&'static str, &'static str) {
    match code {
        0 => ("clear", if is_day { "sun" } else { "moon" }),
        1 => ("mostly clear", if is_day { "sun" } else { "moon" }),
        2 => ("partly cloudy", "partly"),
        3 => ("overcast", "cloud"),
        45 | 48 => ("foggy", "fog"),
        51..=57 => ("drizzly", "rain"),
        61..=67 | 80..=82 => ("rainy", "rain"),
        71..=77 | 85 | 86 => ("snowy", "snow"),
        95..=99 => ("stormy", "storm"),
        _ => ("unsettled", "cloud"),
    }
}

impl Report {
    /// What she says, for `when` = now/today or tomorrow.
    pub fn spoken(&self, when: &str, place: &str) -> String {
        let r = |x: f64| x.round() as i64;
        if when == "week" {
            if self.week.is_empty() {
                return "I couldn't get the seven-day forecast.".into();
            }
            // say the days he asked for, not just tomorrow with "here's the week" in front of it.
            // Out loud the board's short labels fall apart ("Thu" reads as "thoo"), so days
            // after Tomorrow speak their full weekday, taken from the row's own date.
            let days = self
                .week
                .iter()
                .take(5)
                .map(|d| {
                    let label = match d["day"].as_str() {
                        Some(l @ ("Today" | "Tomorrow")) => l.to_string(),
                        _ => d["date"]
                            .as_str()
                            .and_then(|s| s.parse::<chrono::NaiveDate>().ok())
                            .map(|x| x.format("%A").to_string())
                            .or_else(|| d["day"].as_str().map(str::to_owned))
                            .unwrap_or_else(|| "that day".into()),
                    };
                    format!(
                        "{label} high {} and {}",
                        d["hi"].as_f64().map(f64::round).unwrap_or(0.0) as i64,
                        d["condition"].as_str().unwrap_or("unsettled"),
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            return format!("Here's the week in {place}: {days}.");
        }
        if when == "tomorrow" {
            let t = &self.tomorrow;
            let (words, _) = describe(t.code, true);
            let mut s =
                format!("Tomorrow in {place} looks {words}, with a high of {} and a low of {}.", r(t.hi), r(t.lo));
            if t.rain >= 20.0 {
                s += &format!(" {} percent chance of rain.", r(t.rain));
            }
            return s;
        }
        let (words, _) = describe(self.code, self.is_day);
        let mut s = format!("It's {} and {words}", r(self.temp));
        if (self.feels - self.temp).abs() >= 4.0 {
            s += &format!(", feels like {}", r(self.feels));
        }
        s += &format!(". Today's high is {}, low {}.", r(self.today.hi), r(self.today.lo));
        if self.today.rain >= 20.0 {
            s += &format!(" {} percent chance of rain.", r(self.today.rain));
        }
        if self.wind >= 20.0 {
            s += &format!(" Windy, around {} miles an hour.", r(self.wind));
        }
        s
    }

    /// "The sun comes up at 6:38." while it's still dark out this morning (`now` is local "HH:MM").
    pub fn sunrise_line(&self, now: &str) -> Option<String> {
        let rise = self.today.sunrise.as_deref()?;
        if now >= rise || now < "03:00" {
            return None;
        }
        let (h, m) = rise.split_once(':')?;
        let h: u32 = h.parse().ok()?;
        Some(format!("The sun comes up at {}:{m}.", if h.is_multiple_of(12) { 12 } else { h % 12 }))
    }

    /// Conditions right now for the resting screen's weather field (rain falling behind the
    /// clock, snow, fog, the wind's direction): not a scene or a widget.
    pub fn sky(&self) -> Value {
        let (words, icon) = describe(self.code, self.is_day);
        let hours: Vec<Value> = self
            .hours
            .iter()
            .map(|h| json!({"label": h.label, "temp": h.temp.round(), "icon": describe(h.code, h.is_day).1}))
            .collect();
        json!({"t":"sky", "icon": icon, "label": words, "wind": self.wind.round(), "wind_dir": self.wind_dir.round(), "is_day": self.is_day, "hours": hours,
               "week": self.week,
               "sunrise": self.today.sunrise, "sunset": self.today.sunset, "temp": self.temp.round()})
    }

    /// The page's weather scene.
    pub fn display(&self, when: &str) -> Value {
        let r = |x: f64| x.round() as i64;
        if when == "week" {
            return json!({"t":"show", "scene":"weather_week", "week":self.week});
        }
        let tomorrow = when == "tomorrow";
        let (day, code, is_day) =
            if tomorrow { (&self.tomorrow, self.tomorrow.code, true) } else { (&self.today, self.code, self.is_day) };
        let (words, icon) = describe(code, is_day);
        json!({
            "t": "show", "scene": "weather", "hold": 15,
            "weather": {
                "temp": if tomorrow { r(day.hi) } else { r(self.temp) },
                "label": words, "icon": icon,
                "hi": r(day.hi), "lo": r(day.lo), "rain": r(day.rain),
                "when": if tomorrow { "tomorrow" } else { "now" },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_rows_keep_dates_and_do_not_invent_precipitation() {
        let rows = week(&json!({
            "time":["2026-12-03","2026-12-04","2026-12-05"],
            "temperature_2m_max":[55.4,51.7,44.2],
            "temperature_2m_min":[23.3,25.9,17.2],
            "weather_code":[0,61,71],
            "precipitation_probability_max":[null,82.3,47.4]
        }));
        assert_eq!(rows[0]["day"], "Today");
        assert_eq!(rows[1]["day"], "Tomorrow");
        assert_eq!(rows[2]["day"], "Sat");
        assert!(rows[0]["precip"].is_null());
        assert_eq!(rows[1]["precip"], 82.0);
        assert_eq!(rows[2]["condition"], "snowy");
    }

    #[test]
    fn spoken_week_lists_the_days_not_just_tomorrow() {
        let day = |hi, lo, code, rain| Day { hi, lo, code, rain, ..Default::default() };
        let r = Report {
            temp: 40.0,
            feels: 40.0,
            code: 0,
            is_day: true,
            wind: 0.0,
            wind_dir: 0.0,
            hours: Vec::new(),
            today: day(45.0, 33.0, 0, 85.0),
            tomorrow: day(51.0, 38.0, 61, 40.0),
            week: vec![
                json!({"day":"Today","date":"2026-12-03","hi":45.0,"lo":33.0,"condition":"clear"}),
                json!({"day":"Tomorrow","date":"2026-12-04","hi":51.4,"lo":38.0,"condition":"rainy"}),
                json!({"day":"Sat","date":"2026-12-05","hi":48.2,"lo":30.0,"condition":"snowy"}),
            ],
        };
        assert_eq!(
            r.spoken("week", "Springfield"),
            "Here's the week in Springfield: Today high 45 and clear, Tomorrow high 51 and rainy, Saturday high 48 and snowy."
        );
        let r = Report { week: Vec::new(), ..r };
        assert_eq!(r.spoken("week", "Springfield"), "I couldn't get the seven-day forecast.");
    }

    #[test]
    fn spoken_mentions_what_matters() {
        let day = |hi, lo, code, rain| Day { hi, lo, code, rain, ..Default::default() };
        let r = Report {
            temp: 55.2,
            feels: 49.0,
            code: 61,
            is_day: true,
            wind: 25.0,
            wind_dir: 270.0,
            hours: Vec::new(),
            today: day(61.0, 40.0, 61, 60.0),
            tomorrow: day(63.0, 41.0, 2, 5.0),
            week: Vec::new(),
        };
        assert_eq!(
            r.spoken("now", "Springfield"),
            "It's 55 and rainy, feels like 49. Today's high is 61, low 40. 60 percent chance of rain. Windy, around 25 miles an hour."
        );
        assert_eq!(
            r.spoken("tomorrow", "Springfield"),
            "Tomorrow in Springfield looks partly cloudy, with a high of 63 and a low of 41."
        );
    }
}

/// A pinned forecast is a live data source, independent of the main weather scene.
pub async fn run_pinned(cfg: config::Weather, hub: crate::hub::Hub, widgets: crate::widgets::Widgets) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut last_fetch: Option<tokio::time::Instant> = None;
    let mut was_pinned = false;
    let mut retry_after = Duration::from_secs(900);
    loop {
        tick.tick().await;
        let center = widgets.center.get();
        let pinned = widgets.preferences().get("local/weather").is_some_and(|p| p.pinned && !p.hidden)
            || center.mode != "auto" && center.scenes.iter().any(|s| s == "weather");
        if pinned && (!was_pinned || last_fetch.is_none_or(|t| t.elapsed() >= retry_after)) {
            last_fetch = Some(tokio::time::Instant::now());
            match fetch(&cfg).await {
                Ok(report) => {
                    let display = report.display("now");
                    hub.send(json!({"t":"weather","weather":display["weather"]}));
                    retry_after = Duration::from_secs(900);
                }
                Err(e) => {
                    tracing::warn!("pinned weather refresh failed: {e:#}");
                    retry_after = Duration::from_secs(60);
                }
            }
        }
        was_pinned = pinned;
    }
}

/// Keeps the resting screen's weather field current: conditions every 15 minutes.
pub async fn run_sky(cfg: config::Weather, hub: crate::hub::Hub) {
    loop {
        let wait = match fetch(&cfg).await {
            Ok(report) => {
                hub.send(report.sky());
                Duration::from_secs(900)
            }
            Err(e) => {
                tracing::debug!("sky refresh failed: {e:#}");
                Duration::from_secs(120)
            }
        };
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod hourly_tests {
    use super::*;

    #[test]
    fn every_second_hour_with_local_labels() {
        let h = json!({
            "time": (0..13).map(|i| format!("2026-10-24T{:02}:00", 11 + i)).collect::<Vec<_>>(),
            "temperature_2m": (0..13).map(|i| 50.0 + i as f64).collect::<Vec<_>>(),
            "weather_code": vec![3; 13], "is_day": vec![1; 13],
        });
        let hours = hours(&h);
        assert_eq!(hours.len(), 6);
        assert_eq!(
            hours.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(),
            ["1 PM", "3 PM", "5 PM", "7 PM", "9 PM", "11 PM"]
        );
        assert_eq!(hours[0].temp, 52.0);
    }
}

#[cfg(test)]
mod sun {
    use super::*;

    #[test]
    fn sunrise_only_before_it() {
        let r = Report {
            temp: 30.0,
            feels: 30.0,
            code: 0,
            is_day: false,
            wind: 0.0,
            wind_dir: 0.0,
            hours: Vec::new(),
            today: Day { sunrise: Some("06:38".into()), ..Default::default() },
            tomorrow: Day::default(),
            week: Vec::new(),
        };
        assert_eq!(r.sunrise_line("05:50").as_deref(), Some("The sun comes up at 6:38."));
        assert_eq!(r.sunrise_line("07:10"), None);
        assert_eq!(r.sunrise_line("01:00"), None);
    }
}
