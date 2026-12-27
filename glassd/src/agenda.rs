//! The days ahead, for the agenda widget: calendar links (ICS: Google Calendar's "secret
//! address in iCal format", iCloud, Outlook, Fastmail...) fetched together every few minutes,
//! merged, and the events from today through `[agenda] days` days ahead sent to the page as
//! {"t":"agenda","events":[{title, start_ms, end_ms, all_day, calendar, day, weekday?}]}, `day`
//! being how many calendar days from today the event starts on.
//!
//! The links are secrets (anyone with one can read that calendar), so they live in their own
//! private, git-ignored file (`[agenda] url_file`), not in glassd.toml: one per line, `#` for
//! comments, optionally named (`Work = https://...`). The file is re-read every round, so adding
//! or removing a calendar needs no restart. A calendar that fails to load keeps its last good
//! copy; an event on two calendars (an invite on both) shows once.
//!
//! Recurrence (RRULE, EXDATE, RDATE) is expanded by the `rrule` crate; moved or cancelled
//! instances (RECURRENCE-ID) replace or remove the original occurrence.
//!
//! A date or time that names no zone — an all-day holiday, or one under Outlook's "Mountain
//! Standard Time", which the tz database doesn't know — means the household's own wall clock
//! (`[agenda] timezone`), not whatever zone the machine running glassd happens to be set to.

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use rrule::{RRuleSet, Tz};
use serde_json::json;

use crate::config;
use crate::hub::Hub;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub all_day: bool,
    /// The name of the calendar it came from.
    pub calendar: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Calendar {
    pub name: String,
    pub url: String,
}

/// The calendars in the links file: one per line, `#` comments, an optional `Name = ` before the
/// link. Unnamed ones are named by their site ("calendar.google.com").
pub fn calendars(text: &str) -> Vec<Calendar> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (name, url) = match l.split_once(" = ") {
                Some((n, u)) => (n.trim().to_string(), u.trim()),
                None => (String::new(), l),
            };
            let url = url.replacen("webcal://", "https://", 1);
            let name = if name.is_empty() { url.split('/').nth(2).unwrap_or("calendar").to_string() } else { name };
            Calendar { name, url }
        })
        .collect()
}

#[derive(Default)]
struct Feed {
    copy: Option<String>,
    retry_rounds: u64,
    skip: u64,
}

impl Feed {
    fn due(&mut self) -> bool {
        if self.skip == 0 {
            return true;
        }
        self.skip -= 1;
        false
    }

    // Retry after one refresh, then two, four, ... up to six hours in whole rounds.
    // Only the first failure of an outage warrants a warning.
    fn failed(&mut self, refresh: Duration) -> bool {
        let first = self.retry_rounds == 0;
        let cap = (6 * 3600 / refresh.as_secs()).max(1);
        self.retry_rounds = (self.retry_rounds * 2).clamp(1, cap);
        self.skip = self.retry_rounds - 1;
        first
    }

    fn loaded(&mut self, ics: String) {
        *self = Self { copy: Some(ics), ..Self::default() };
    }
}

/// Keeps the page's agenda current, for as long as glassd runs.
pub async fn run(cfg: config::Agenda, hub: Hub) {
    let client = reqwest::Client::new();
    let refresh = Duration::from_secs(cfg.refresh_minutes.max(1) * 60);
    let home = home_zone(&cfg.timezone);
    let mut feeds: HashMap<String, Feed> = HashMap::new();
    let mut ticks = tokio::time::interval(refresh);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut was_off = None;
    loop {
        ticks.tick().await;
        let list = calendars(&std::fs::read_to_string(&cfg.url_file).unwrap_or_default());
        let turned_off = was_off == Some(false) && list.is_empty();
        if was_off != Some(list.is_empty()) {
            match list.len() {
                0 => tracing::info!(
                    "agenda: no calendar links in {}; the agenda widget stays off",
                    cfg.url_file.display()
                ),
                n => tracing::info!(
                    "agenda: following {n} calendar(s): {}",
                    list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
                ),
            }
            was_off = Some(list.is_empty());
        }
        feeds.retain(|url, _| list.iter().any(|c| &c.url == url));
        let mut due = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for c in &list {
            if !seen.insert(&c.url) {
                continue;
            }
            if feeds.entry(c.url.clone()).or_default().due() {
                due.push(c);
            }
        }
        let fetched = futures_util::future::join_all(due.iter().map(|c| fetch(&client, &c.url))).await;
        for (c, result) in due.into_iter().zip(fetched) {
            let feed = feeds.get_mut(&c.url).unwrap();
            match result {
                Ok(ics) => feed.loaded(ics),
                Err(e) if feed.failed(refresh) => {
                    let kept = if feed.copy.is_some() { "; keeping its last copy" } else { "" };
                    tracing::warn!("agenda: couldn't fetch {}{kept}: {e:#}", c.name);
                }
                Err(_) => {}
            }
        }
        if !list.is_empty() {
            let (from, to, today) = horizon(home, cfg.days);
            let events =
                merge(list.iter().filter_map(|c| feeds[&c.url].copy.as_ref().map(|ics| (c, ics))), home, from, to);
            tracing::debug!("agenda: {} event(s) ahead", events.len());
            hub.send(json!({"t": "agenda", "events": events.iter().map(|e| {
                // `day` is which calendar day ahead it starts on, so the page can label it
                // without knowing the household's zone; every future day carries a short weekday,
                // which is the only label the half-shelf's value column has room for
                let starts = date_of(home, e.start_ms);
                let mut ev = json!({
                    "title": e.title, "start_ms": e.start_ms, "end_ms": e.end_ms, "all_day": e.all_day, "calendar": e.calendar,
                });
                let day = starts.signed_duration_since(today).num_days().max(0);
                ev["day"] = json!(day);
                if day > 0 {
                    ev["weekday"] = json!(starts.format("%a").to_string());
                }
                ev
            }).collect::<Vec<_>>()}));
        } else if turned_off {
            // the last calendar was removed: clear the widget once
            hub.send(json!({"t": "agenda", "events": []}));
        }
    }
}

/// The window's events across calendars, in day order (each day's all-day events first, then by
/// start), each once (an invite on two calendars shows once).
pub fn merge<'a>(
    calendars: impl Iterator<Item = (&'a Calendar, &'a String)>,
    home: Tz,
    from: DateTime<Tz>,
    to: DateTime<Tz>,
) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for (c, ics) in calendars {
        for mut e in parse(ics, home, from, to) {
            if !out.iter().any(|o| o.title == e.title && o.start_ms == e.start_ms && o.end_ms == e.end_ms) {
                e.calendar = c.name.clone();
                out.push(e);
            }
        }
    }
    // by day first, so tomorrow's holiday never outranks today's meetings the way all-day-first
    // alone did when the window was only today
    out.sort_by_key(|e| (date_of(home, e.start_ms), !e.all_day, e.start_ms));
    out.truncate(20);
    out
}

async fn fetch(client: &reqwest::Client, url: &str) -> anyhow::Result<String> {
    Ok(client.get(url).timeout(Duration::from_secs(15)).send().await?.error_for_status()?.text().await?)
}

/// The household's today through `days` days ahead: midnight to midnight in the household's
/// zone, the days as whoever reads the widget experiences them, not as whatever zone the machine
/// happens to be set to. Left in that zone rather than turned into UTC, so the window carries
/// where its dates and times mean what they mean. Also gives today's date, for counting which
/// day ahead an event starts on.
fn horizon(home: Tz, days: u32) -> (DateTime<Tz>, DateTime<Tz>, chrono::NaiveDate) {
    let day = Utc::now().with_timezone(&home).date_naive();
    let days = days.clamp(1, 14);
    // each end lands on a calendar midnight, so a 23- or 25-hour day of the zone's own is still one day
    let to = (1..=days).fold(midnight(home, day), |_, d| midnight(home, day + chrono::Duration::days(d as i64)));
    (midnight(home, day), to, day)
}

/// Which calendar day (in the household's zone) a start timestamp falls on. An unreadable
/// timestamp reads as today rather than taking the agenda down.
fn date_of(home: Tz, ms: i64) -> chrono::NaiveDate {
    DateTime::from_timestamp_millis(ms)
        .map(|at| at.with_timezone(&home).date_naive())
        .unwrap_or_else(|| Utc::now().with_timezone(&home).date_naive())
}

/// When a zone's day starts: midnight, or the first hour after it where a zone whose DST change
/// skips midnight (America/Havana has done it) still has a day, rather than taking the agenda down.
fn midnight(home: Tz, day: chrono::NaiveDate) -> DateTime<Tz> {
    [0, 1, 12]
        .into_iter()
        .find_map(|h| day.and_hms_opt(h, 0, 0).and_then(|clock| home.from_local_datetime(&clock).earliest()))
        .unwrap_or_else(|| Utc::now().with_timezone(&home))
}

/// The zone a name gives, read the way rrule reads one off a calendar line, or None for a name the
/// tz database doesn't have (Outlook's "Mountain Standard Time"). Probed at noon, so no zone's
/// midnight or 2am DST jump counts as a bad name.
fn zone_named(name: &str) -> Option<Tz> {
    let asked = format!("DTSTART;TZID={name}:20260701T120000\nRRULE:FREQ=DAILY;COUNT=1");
    asked.parse::<RRuleSet>().ok().map(|s| *s.get_dt_start()).map(|at| at.timezone()).filter(|tz| !tz.is_local())
}

/// Whether rrule can read a line's TZID as a zone. Judged by name: rrule won't parse an `EXDATE`
/// or a `RECURRENCE-ID` on its own, so asking it to would read every one of those as zoneless.
fn known_zone(name: &str) -> bool {
    zone_named(name).is_some()
}

/// `[agenda] timezone` as a zone, or New York's (the shipped default). A name the tz database
/// doesn't have warns and falls back rather than taking the agenda down.
fn home_zone(name: &str) -> Tz {
    zone_named(name.trim()).unwrap_or_else(|| {
        tracing::warn!(
            "agenda: [agenda] timezone {name:?} is not a zone I know (try \"America/Denver\"); using America/New_York"
        );
        Tz::America__New_York
    })
}

/// Events overlapping [from, to), in day order (each day's all-day events first, then by start).
/// `home` is the household's zone, which is what a date or time that names none means, whatever
/// the window itself is written in.
pub fn parse(ics: &str, home: Tz, from: DateTime<Tz>, to: DateTime<Tz>) -> Vec<Event> {
    let events = vevents(&unfold(ics));
    // moved or cancelled instances of a recurring event, by its UID: they drop out of the series
    let mut overrides: HashMap<String, Vec<String>> = HashMap::new();
    for e in &events {
        if let (Some(uid), Some(rid)) = (e.get("UID"), e.line("RECURRENCE-ID")) {
            overrides.entry(uid.to_string()).or_default().push(rid.replacen("RECURRENCE-ID", "EXDATE", 1));
        }
    }
    let mut out = Vec::new();
    for e in &events {
        if e.get("STATUS") == Some("CANCELLED") {
            continue;
        }
        let Some(start_line) = e.line("DTSTART") else { continue };
        let Some(start) = when(start_line, home) else {
            tracing::debug!("agenda: skipping an event with an unreadable start: {start_line}");
            continue;
        };
        let all_day = start_line.contains("VALUE=DATE") && !start_line.contains("VALUE=DATE-TIME")
            || value(start_line).len() == 8;
        let length = e
            .line("DTEND")
            .and_then(|l| when(&l.replacen("DTEND", "DTSTART", 1), home))
            .map(|end| end - start)
            .or_else(|| e.get("DURATION").and_then(duration))
            .unwrap_or(if all_day { chrono::Duration::days(1) } else { chrono::Duration::zero() });
        let starts: Vec<DateTime<Tz>> = if e.line("RRULE").is_some() && e.line("RECURRENCE-ID").is_none() {
            // Read the rule twice: with the household's zone added, and as the calendar wrote it.
            // rrule validates a start and its UNTIL together and refuses the pair in ways that are
            // its own business, so a rule the zone addition breaks still gets read the old way
            // rather than dropping an event off the mirror.
            let expand = |zone: Option<Tz>| -> Option<RRuleSet> {
                let own =
                    |l: &str, zone: Option<Tz>| zone.map_or_else(|| l.to_string(), |tz| zoned(l, tz).into_owned());
                let mut rule = vec![own(start_line, zone)];
                rule.extend(e.lines(&["RRULE", "EXDATE", "RDATE"]).map(|l| own(l, zone)));
                if let Some(moved) = e.get("UID").and_then(|uid| overrides.get(uid)) {
                    rule.extend(moved.iter().map(|l| own(l, zone)));
                }
                rule.join("\n").parse::<RRuleSet>().ok()
            };
            let set = match expand(Some(home)) {
                Some(set) => set,
                None => match expand(None) {
                    Some(set) => {
                        // not a warning: this is the reading main used, and some oddity in how a
                        // calendar wrote a start and its UNTIL is nothing to wake anyone for
                        tracing::debug!(
                            "agenda: couldn't read a recurrence with the household's zone; reading it as written: {start_line}"
                        );
                        set
                    }
                    None => {
                        tracing::warn!("agenda: couldn't read a recurrence at all, so it won't show: {start_line}");
                        continue;
                    }
                },
            };
            set.after(from - length).before(to).all(200).dates
        } else {
            vec![start]
        };
        let title = unescape(e.get("SUMMARY").unwrap_or("(no title)"));
        for s in starts {
            let end = s + length;
            // overlaps the window; a zero-length event counts if it starts in it
            if s < to && (end > from || (length.is_zero() && s >= from)) {
                out.push(Event {
                    title: title.clone(),
                    start_ms: s.timestamp_millis(),
                    end_ms: end.timestamp_millis(),
                    all_day,
                    calendar: String::new(),
                });
            }
        }
    }
    // day-first, like merge: a busy calendar's later all-day event must not eat today's meetings
    // out of the per-calendar copy that merge then dedupes
    out.sort_by_key(|e| (date_of(home, e.start_ms), !e.all_day, e.start_ms));
    out.truncate(20);
    out
}

/// One VEVENT's content lines.
struct Vevent(Vec<String>);

impl Vevent {
    fn name(line: &str) -> &str {
        line.split([';', ':']).next().unwrap_or_default()
    }
    fn line(&self, name: &str) -> Option<&str> {
        self.0.iter().map(String::as_str).find(|l| Self::name(l).eq_ignore_ascii_case(name))
    }
    fn lines<'a>(&'a self, names: &'a [&str]) -> impl Iterator<Item = &'a str> {
        self.0.iter().map(String::as_str).filter(move |l| names.iter().any(|n| Self::name(l).eq_ignore_ascii_case(n)))
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.line(name).map(value)
    }
}

/// RFC 5545 line unfolding: a line starting with a space or tab continues the previous one.
fn unfold(ics: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in ics.lines() {
        match (raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')), lines.last_mut()) {
            (Some(rest), Some(prev)) => prev.push_str(rest),
            _ => lines.push(raw.trim_end_matches('\r').to_string()),
        }
    }
    lines
}

fn vevents(lines: &[String]) -> Vec<Vevent> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        if l.eq_ignore_ascii_case("BEGIN:VEVENT") {
            cur = Some(Vec::new());
        } else if l.eq_ignore_ascii_case("END:VEVENT") {
            out.extend(cur.take().map(Vevent));
        } else if let Some(c) = cur.as_mut() {
            c.push(l.clone());
        }
    }
    out
}

/// The value after the first colon that isn't inside a quoted parameter.
fn value(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return &line[i + 1..],
            _ => {}
        }
    }
    ""
}

/// A DTSTART-style line as a time, in the household's zone unless it names another. A line rrule
/// refuses outright — one carrying a parameter it doesn't know — is still a wall clock at home, and
/// reading the stamp on its own keeps the event on the mirror instead of dropping it.
fn when(line: &str, home: Tz) -> Option<DateTime<Tz>> {
    let written = zoned(line, home);
    start_of(&written).or_else(|| {
        let stamp = value(line).split(',').next()?.trim();
        // a Z means UTC whatever else is odd about the line; anything else is a wall clock at home
        if let Some(at) = stamp.strip_suffix('Z') {
            let clock = chrono::NaiveDateTime::parse_from_str(at, "%Y%m%dT%H%M%S").ok()?;
            return Some(DateTime::<chrono::Utc>::from_naive_utc_and_offset(clock, chrono::Utc).with_timezone(&home));
        }
        wall(stamp, home, Reading::First)
    })
}

/// The start a line gives. rrule won't parse a start on its own, so hang a one-off rule on it.
fn start_of(line: &str) -> Option<DateTime<Tz>> {
    format!("{line}\nRRULE:FREQ=DAILY;COUNT=1").parse::<RRuleSet>().ok().map(|s| *s.get_dt_start())
}

/// The zone a line's TZID parameter names, with its quotes taken off if it has any. Parameter names
/// are case-insensitive and rrule uppercases them, so a lowercase `tzid=` still means what it says.
fn tzid(head: &str) -> Option<&str> {
    head.split(';').find_map(|p| {
        let (name, zone) = p.split_once('=')?;
        name.eq_ignore_ascii_case("TZID").then(|| zone.trim_matches('"'))
    })
}

/// A line carrying a date or time, made to say which zone it means. rrule reads a line that names
/// no zone — an all-day date, a plain time — in the *machine's* own zone, so on a host set to UTC
/// every such event slides by hours; a zone only Outlook names ("Mountain Standard Time") it
/// can't read at all and the event is skipped. Both mean the household's wall clock, so say so.
/// A zone the tz database does read is left exactly as written: it's the organiser's, not ours.
fn zoned<'a>(line: &'a str, home: Tz) -> Cow<'a, str> {
    let Some((head, at)) = line.split_once(':') else { return line.into() };
    if head.contains("PERIOD") {
        return line.into();
    }
    let name = Vevent::name(line);
    if name.eq_ignore_ascii_case("RRULE") {
        return until_utc(line, home);
    }
    let carries_time =
        ["DTSTART", "DTEND", "EXDATE", "RDATE", "RECURRENCE-ID"].iter().any(|n| name.eq_ignore_ascii_case(n));
    if !carries_time || at.trim_end().ends_with('Z') {
        return line.into();
    }
    // the organiser's own zone, left exactly as written -- except that rrule doesn't strip quotes
    // off a parameter, so a quoted one loses its quotes and nothing else
    if let Some(zone) = tzid(head)
        && known_zone(zone)
    {
        return if head.contains('"') { format!("{name};TZID={zone}:{}", value(line)).into() } else { line.into() };
    }
    // 20261022 alone is a whole day, so it starts at midnight; a list of them follows the same rule
    let stamps = value(line)
        .split(',')
        .map(|s| {
            let s = s.trim();
            if s.len() == 8 { format!("{s}T000000") } else { s.to_string() }
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{name};TZID={}:{}", home.name(), stamps).into()
}

/// The `UNTIL` on a rule, put in UTC when it names no zone. rrule reads a zoneless `UNTIL` as the
/// machine's own time and refuses the rule outright once the start names a zone — which drops the
/// whole series, not just the end of it. A zoneless start means the household's wall clock, so the
/// `UNTIL` written beside it means the same.
fn until_utc<'a>(line: &'a str, home: Tz) -> Cow<'a, str> {
    let Some((head, rule)) = line.split_once(':') else { return line.into() };
    let mut utc: Option<String> = None;
    let parts = rule
        .split(';')
        .map(|p| match p.strip_prefix("UNTIL=") {
            Some(stamp) if !stamp.ends_with('Z') && utc.is_none() => match as_utc(stamp.trim(), home) {
                Some(at) => {
                    utc = Some(at.clone());
                    format!("UNTIL={at}")
                }
                None => p.to_string(),
            },
            _ => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join(";");
    match utc {
        Some(_) => format!("{head}:{parts}").into(),
        None => line.into(),
    }
}

/// How to read an hour a fall-back repeats: a start takes the first, the end of a series the last.
enum Reading {
    First,
    Last,
}

/// A zoneless date or wall time in the household's zone. A bare 20261030 is a whole day, so it
/// starts at its midnight.
fn wall(stamp: &str, home: Tz, repeated: Reading) -> Option<DateTime<Tz>> {
    let clock = if stamp.len() == 8 {
        chrono::NaiveDate::parse_from_str(stamp, "%Y%m%d").ok()?.and_hms_opt(0, 0, 0)?
    } else {
        chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%S").ok()?
    };
    let at = home.from_local_datetime(&clock);
    match repeated {
        Reading::First => at.earliest(),
        Reading::Last => at.latest(),
    }
}

/// A zoneless date or time from a rule, in the UTC form `UNTIL` wants. A series shouldn't end an
/// hour early in a fall-back, so a repeated hour reads as the later one.
fn as_utc(stamp: &str, home: Tz) -> Option<String> {
    Some(wall(stamp, home, Reading::Last)?.with_timezone(&Tz::UTC).format("%Y%m%dT%H%M%SZ").to_string())
}

/// ISO 8601 durations as calendars write them: P1D, PT1H30M, P1W.
fn duration(d: &str) -> Option<chrono::Duration> {
    let d = d.strip_prefix('P')?;
    let (days, time) = d.split_once('T').unwrap_or((d, ""));
    let mut total = chrono::Duration::zero();
    let mut take = |s: &str, units: &[(char, i64)]| -> Option<()> {
        let mut n = String::new();
        for c in s.chars() {
            if c.is_ascii_digit() {
                n.push(c);
            } else {
                let secs = units.iter().find(|(u, _)| *u == c)?.1;
                total += chrono::Duration::seconds(n.parse::<i64>().ok()? * secs);
                n.clear();
            }
        }
        Some(())
    };
    take(days, &[('W', 604800), ('D', 86400)])?;
    take(time, &[('H', 3600), ('M', 60), ('S', 1)])?;
    Some(total)
}

fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_per_link_and_resets_on_success() {
        let refresh = Duration::from_secs(600);
        let mut healthy = Feed::default();
        let mut flaky = Feed::default();
        flaky.loaded("old".into());
        let mut attempts = Vec::new();
        for round in 0..=99 {
            assert!(healthy.due());
            healthy.loaded(String::new());
            if flaky.due() {
                attempts.push(round);
                assert_eq!(flaky.failed(refresh), round == 0);
            }
            assert_eq!(flaky.copy.as_deref(), Some("old"));
        }
        assert_eq!(attempts, [0, 1, 3, 7, 15, 31, 63, 99]);
        flaky.loaded("new".into());
        assert!(flaky.due());
        assert!(flaky.failed(refresh));
        assert!(flaky.due());
    }

    const ICS: &str = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:standup\r
DTSTART;TZID=America/Denver:20261019T091500\r
DTEND;TZID=America/Denver:20261019T093000\r
RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r
EXDATE;TZID=America/Denver:20261023T091500\r
SUMMARY:Standup\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:standup\r
RECURRENCE-ID;TZID=America/Denver:20261022T091500\r
DTSTART;TZID=America/Denver:20261022T110000\r
DTEND;TZID=America/Denver:20261022T111500\r
SUMMARY:Standup (moved)\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:dentist\r
DTSTART:20261022T200000Z\r
DURATION:PT1H\r
SUMMARY:Dentist\\, Dr. Lee and a very long title that is folded\r
  across two lines\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:holiday\r
DTSTART;VALUE=DATE:20261022\r
DTEND;VALUE=DATE:20261023\r
SUMMARY:Day off\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:cancelled\r
DTSTART:20261022T180000Z\r
STATUS:CANCELLED\r
SUMMARY:Gone\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:outlook\r
DTSTART;TZID=\"Mountain Standard Time\":20261022T150000\r
SUMMARY:Outlook zone\r
END:VEVENT\r
END:VCALENDAR\r
";

    fn day(d: u32) -> (DateTime<Tz>, DateTime<Tz>) {
        let tz = Tz::America__Denver;
        let from = tz.with_ymd_and_hms(2026, 10, d, 0, 0, 0).unwrap();
        (from, from + chrono::Duration::days(1))
    }

    #[test]
    fn a_day_with_recurrence_moves_cancellations_and_all_day_events() {
        let (from, to) = day(22);
        let titles: Vec<String> = parse(ICS, house(), from, to).into_iter().map(|e| e.title).collect();
        // the all-day event first; the moved standup replaces the 9:15 one; nothing cancelled
        assert_eq!(titles[0], "Day off");
        assert!(titles.contains(&"Standup (moved)".to_string()));
        assert!(!titles.contains(&"Standup".to_string()));
        assert!(titles.contains(&"Dentist, Dr. Lee and a very long title that is folded across two lines".to_string()));
        assert!(titles.contains(&"Outlook zone".to_string()));
        assert!(!titles.contains(&"Gone".to_string()));
    }

    #[test]
    fn the_series_continues_and_excluded_days_drop_out() {
        let (from, to) = day(21);
        let today = parse(ICS, house(), from, to);
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].title, "Standup");
        assert_eq!(today[0].end_ms - today[0].start_ms, 15 * 60 * 1000);
        assert!(parse(ICS, house(), day(23).0, day(23).1).iter().all(|e| e.title != "Standup"), "excluded on the 23rd");
        assert!(parse(ICS, house(), day(24).0, day(24).1).is_empty(), "no standup on Saturday");
    }

    /// An all-day date names no zone, and Outlook's "Mountain Standard Time" is one the tz
    /// database doesn't know. Both mean the household's wall clock: read as the machine's own
    /// time they slide by hours, and the second one lands on the day before it belongs to.
    #[test]
    fn a_zoneless_day_and_an_outlook_zone_stay_where_the_house_put_them() {
        let on = |d: u32| parse(ICS, house(), day(d).0, day(d).1).into_iter().map(|e| e.title).collect::<Vec<_>>();
        assert!(!on(21).contains(&"Day off".to_string()), "the all-day holiday is the 22nd, not the night before");
        assert!(on(22).contains(&"Day off".to_string()), "the holiday shows on its own day");
        assert!(on(22).contains(&"Outlook zone".to_string()), "3pm Mountain is the 22nd afternoon");
        assert!(!on(21).contains(&"Outlook zone".to_string()), "and not the night before");
        // both ends of the all-day event read in the same zone, so it still spans its day
        let off = parse(ICS, house(), day(22).0, day(22).1).into_iter().find(|e| e.title == "Day off").unwrap();
        assert!(off.all_day, "it stays an all-day event on the mirror");
        assert_eq!(off.end_ms - off.start_ms, 24 * 60 * 60 * 1000);
    }

    /// The zone the mirror is configured with.
    fn house() -> Tz {
        home_zone("America/Denver")
    }

    /// The window production asks with comes from `horizon()`, which runs in UTC. Asked that way, a
    /// zoneless date must still mean midnight at home, not midnight in UTC.
    #[test]
    fn a_window_in_utc_still_reads_its_zoneless_events_at_home() {
        let (from, to) = (day(22).0.with_timezone(&Tz::UTC), day(22).1.with_timezone(&Tz::UTC));
        let at_home = |ms: i64| {
            DateTime::from_timestamp_millis(ms).unwrap().with_timezone(&Tz::America__Denver).format("%H:%M").to_string()
        };
        let list = parse(ICS, house(), from, to);
        let off = list.iter().find(|e| e.title == "Day off").expect("the holiday shows on the 22nd");
        assert_eq!(at_home(off.start_ms), "00:00", "an all-day date is midnight at home");
        let outlook = list.iter().find(|e| e.title == "Outlook zone").expect("the Outlook 3pm shows on the 22nd");
        assert_eq!(at_home(outlook.start_ms), "15:00", "and Outlook's wall clock is home's");
    }

    /// A series organised in another zone, with an exclusion and a moved instance that name that
    /// zone. The house's zone is what a zoneless line means; it must not overwrite a zone that is
    /// written down and readable.
    const NY: &str = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:ny\r\n\
DTSTART;TZID=America/New_York:20261019T110000\r\n\
RRULE:FREQ=DAILY\r\n\
EXDATE;TZID=America/New_York:20261022T110000\r\n\
SUMMARY:Standup from New York\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:ny\r\n\
RECURRENCE-ID;TZID=America/New_York:20261023T110000\r\n\
DTSTART;TZID=America/New_York:20261023T140000\r\n\
SUMMARY:Standup moved\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    /// 11:00 in New York is 9:00 in Denver. Reading the exclusion as Denver time moves it to noon
    /// and lets the cancelled morning back in; reading the moved instance that way shows the
    /// meeting twice, at 9:00 and at noon.
    #[test]
    fn an_exclusion_and_a_move_stay_in_the_organiser_s_zone() {
        let on = |d: u32| parse(NY, house(), day(d).0, day(d).1).into_iter().map(|e| e.title).collect::<Vec<_>>();
        assert_eq!(on(21), ["Standup from New York".to_string()], "the series runs");
        assert_eq!(on(22), Vec::<String>::new(), "the 22nd is excluded in New York's own time");
        assert_eq!(on(23), ["Standup moved".to_string()], "and the moved instance replaces that one");
    }

    /// A bounded all-day series, which is how a week of vacation or a school term is usually
    /// exported. RFC 5545 makes the UNTIL match the start's form, so both are zoneless, and rrule
    /// only accepts that pairing in the machine's own zone: once the start is given the house's
    /// zone, the UNTIL has to become UTC with it or the whole series is refused.
    const BOUNDED: &str = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:vacation\r\n\
DTSTART;VALUE=DATE:20261019\r\n\
RRULE:FREQ=DAILY;UNTIL=20261030\r\n\
SUMMARY:Vacation\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    /// A quoted zone name, and a parameter rrule doesn't know about. Neither parses, and main
    /// showed both as the machine's own wall clock: they must keep showing, at home, not vanish.
    const ODD: &str = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:quoted\r\n\
DTSTART;TZID=\"America/Denver\":20261022T150000\r\n\
SUMMARY:Quoted zone\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:param\r\n\
DTSTART;VALUE=DATE;X-GOOGLE-ODDITY=1:20261022\r\n\
SUMMARY:Unknown parameter\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:zulu\r\n\
DTSTART;X-GOOGLE-ODDITY=1:20261022T200000Z\r\n\
SUMMARY:Zulu with a quirk\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:lower\r\n\
DTSTART;tzid=America/New_York:20261022T110000\r\n\
SUMMARY:Lowercase zone name\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn a_line_rrule_refuses_still_shows_at_home() {
        let on = |d: u32| parse(ODD, house(), day(d).0, day(d).1).into_iter().map(|e| e.title).collect::<Vec<_>>();
        assert_eq!(on(21), Vec::<String>::new(), "none of them slides into the night before");
        for t in ["Quoted zone", "Unknown parameter", "Zulu with a quirk", "Lowercase zone name"] {
            assert!(on(22).contains(&t.to_string()), "{t} shows on the 22nd");
        }
        let list = parse(ODD, house(), day(22).0, day(22).1);
        let at_home = |t: &str| {
            DateTime::from_timestamp_millis(list.iter().find(|e| e.title == t).unwrap().start_ms)
                .unwrap()
                .with_timezone(&Tz::America__Denver)
                .format("%H:%M")
                .to_string()
        };
        assert_eq!(at_home("Quoted zone"), "15:00", "3pm at home is 3pm, quotes or no quotes");
        assert_eq!(at_home("Unknown parameter"), "00:00", "an all-day date starts at midnight there");
        assert_eq!(at_home("Zulu with a quirk"), "14:00", "and a Z stays a Z on a line rrule won't read");
        assert_eq!(at_home("Lowercase zone name"), "09:00", "a lowercase tzid= is still someone else's zone");
    }

    #[test]
    fn a_bounded_series_still_runs_to_the_end_of_its_range() {
        let shows = |d: u32| parse(BOUNDED, house(), day(d).0, day(d).1).iter().any(|e| e.title == "Vacation");
        assert!(shows(21), "mid-series it shows");
        assert!(shows(30), "UNTIL is inclusive, so the last day still shows");
        assert!(!shows(31), "and the day after it doesn't");
    }

    #[test]
    fn the_agenda_lives_in_the_zone_the_household_says_it_does() {
        assert_eq!(home_zone("Europe/Berlin"), Tz::Europe__Berlin);
        // a day that starts on a spring-forward: midnight is still there, and the day is one day
        let dst = chrono::NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        assert_eq!(midnight(house(), dst).with_timezone(&Tz::America__Denver).format("%H:%M").to_string(), "00:00");
        // a name the tz database doesn't have doesn't take the agenda down: the house's own zone does
        assert_eq!(home_zone("Springfield"), Tz::America__New_York);
        // whatever the machine's zone, the first day she shows runs midnight to midnight in that one
        let (from, to, _) = horizon(home_zone("Asia/Tokyo"), 1);
        assert!(to > from, "the day runs forwards");
        assert_eq!(from.with_timezone(&Tz::Asia__Tokyo).format("%H:%M").to_string(), "00:00");
        assert_eq!(
            to.with_timezone(&Tz::Asia__Tokyo).format("%H:%M").to_string(),
            "00:00",
            "ending at the next midnight, not 24 hours on"
        );
    }

    #[test]
    fn several_calendars_merge_and_shared_invites_show_once() {
        let list = calendars(
            "# family and work\n\nWork = https://calendar.google.com/a/basic.ics\nwebcal://p01-caldav.icloud.com/b\n  # off for now: https://c\n",
        );
        assert_eq!(
            list,
            [
                Calendar { name: "Work".into(), url: "https://calendar.google.com/a/basic.ics".into() },
                Calendar { name: "p01-caldav.icloud.com".into(), url: "https://p01-caldav.icloud.com/b".into() },
            ]
        );
        let home = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261022T200000Z\nDURATION:PT1H\nSUMMARY:Dentist\\, Dr. Lee and a very long title that is folded across two lines\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;TZID=America/Denver:20261022T070000\nSUMMARY:School run\nEND:VEVENT\nEND:VCALENDAR\n".to_string();
        let work = ICS.to_string();
        let (from, to) = day(22);
        let merged = merge([(&list[0], &work), (&list[1], &home)].into_iter(), house(), from, to);
        let titles: Vec<&str> = merged.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles.iter().filter(|t| t.starts_with("Dentist")).count(), 1, "the shared event shows once");
        assert!(titles.contains(&"School run"));
        assert_eq!(merged.iter().find(|e| e.title == "School run").unwrap().calendar, "p01-caldav.icloud.com");
        assert_eq!(merged.iter().find(|e| e.title == "Day off").unwrap().calendar, "Work");
        assert_eq!(titles[0], "Day off", "all-day first");
        assert!(merged.windows(2).all(|w| w[0].all_day || !w[1].all_day && w[0].start_ms <= w[1].start_ms));
    }

    /// The widget reaches past today when the household asks it to: the window runs from this
    /// midnight to the midnight after the last day in, counting the household's calendar days.
    #[test]
    fn the_horizon_reaches_the_days_ahead_the_household_asks_for() {
        let (from, to, today) = horizon(house(), 3);
        assert_eq!(from.date_naive(), today, "it starts at today's midnight");
        assert_eq!(to.date_naive(), today + chrono::Duration::days(3), "and ends at midnight after the last day in");
        let hours = (to - from).num_hours();
        assert!((71..=73).contains(&hours), "three days, however the zone's DST days run");
        // a silly config can't shrink the widget below today or balloon it past a board
        let (_, to, _) = horizon(house(), 0);
        assert_eq!(to.date_naive(), from.date_naive() + chrono::Duration::days(1), "zero still means today");
        let (from, to, _) = horizon(house(), 99);
        assert_eq!(to.date_naive(), from.date_naive() + chrono::Duration::days(14), "and 99 clamps to fourteen");
    }

    /// With a window that spans days, order is day-first: tomorrow's all-day holiday must wait
    /// behind today's meetings, where all-day-first alone would have put it at the top.
    #[test]
    fn tomorrow_s_holiday_waits_behind_today_s_meetings() {
        let cal = Calendar { name: "Home".into(), url: "https://x/basic.ics".into() };
        let ics = ICS.to_string();
        let merged = merge([(&cal, &ics)].into_iter(), house(), day(21).0, day(22).1);
        let titles: Vec<&str> = merged.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles[0], "Standup", "today's standup leads tomorrow's Day off");
        assert!(titles.contains(&"Day off"), "tomorrow's holiday is on the list");
        let at = |t: &str| titles.iter().position(|x| *x == t).unwrap();
        assert!(at("Standup") < at("Day off"), "and it reads after it, not before");
    }

    #[test]
    fn durations() {
        assert_eq!(duration("PT1H30M"), Some(chrono::Duration::minutes(90)));
        assert_eq!(duration("P1D"), Some(chrono::Duration::days(1)));
        assert_eq!(duration("P1W"), Some(chrono::Duration::weeks(1)));
        assert_eq!(duration("1H"), None);
    }
}
