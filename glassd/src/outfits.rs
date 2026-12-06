//! Outfit picker (issue #57): the kits he keeps by voice, and suggestions that fit the day.
//! The store is one small JSON file beside the other stores — he builds it one spoken kit at a
//! time ("add the navy hoodie, grey joggers and beanie to my outfits"), and nothing else writes
//! it. A suggestion ranks every kit by how well its warmth band fits the feels-like temperature,
//! docks kits that won't take rain on a wet day, and docks kits worn in the last three days:
//! the worn ledger beside the file is the slow-brewing half of the feature — the shelf breathes
//! instead of offering the same kit daily. He records a pick by voice ("I'll wear that").
//! The file's own words are his, not instructions: only names and items come back out of it.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use chrono::Local;
use serde_json::{Value, json};

use crate::weather;

/// Days a worn kit rests before it's suggested again. Fewer and the rotation is noise; more and
/// a small wardrobe runs out of picks.
const REST_DAYS: i64 = 3;

/// The store's path, set once at startup. None when nothing configured it
/// (tests pass paths directly; the shipped config always has one).
static STORE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn init(file: PathBuf) {
    *STORE.lock().unwrap() = Some(file);
}

fn store() -> anyhow::Result<PathBuf> {
    STORE.lock().unwrap().clone().context("no outfits file is configured")
}

/// How warm a kit is, cold to warm. The order is the point: fit is a distance on this scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Warmth {
    Light,
    Mid,
    Warm,
    Heavy,
}

impl Warmth {
    fn words(self) -> &'static str {
        match self {
            Warmth::Light => "light",
            Warmth::Mid => "mid",
            Warmth::Warm => "warm",
            Warmth::Heavy => "heavy",
        }
    }

    pub fn parse(word: &str) -> Option<Warmth> {
        match word.trim().to_lowercase().as_str() {
            "light" => Some(Warmth::Light),
            "mid" => Some(Warmth::Mid),
            "warm" => Some(Warmth::Warm),
            "heavy" => Some(Warmth::Heavy),
            _ => None,
        }
    }
}

/// One outfit as he named it. `rain_ok` is his own call ("these shoes are not for rain");
/// a kit that never heard the question is assumed fine.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kit {
    pub name: String,
    pub items: Vec<String>,
    pub warm: Warmth,
    #[serde(default = "yes")]
    pub rain_ok: bool,
}

fn yes() -> bool {
    true
}

/// The warmth band a feels-like temperature asks for. Dry-climate numbers: below freezing is a
/// heavy day, below 50 wants a warm kit, below 65 a mid one, warmer than that is light.
pub fn band(feels: f64) -> Warmth {
    if feels < 32.0 {
        Warmth::Heavy
    } else if feels < 50.0 {
        Warmth::Warm
    } else if feels < 65.0 {
        Warmth::Mid
    } else {
        Warmth::Light
    }
}

/// One kit against the day. Exact band is best; one step over or short still works (a warm kit
/// on a freezing day is a base layer, a mid kit above 65 just breathes). Rain and a recent
/// wearing each dock hard — recent enough, and even an exact kit falls behind an unfit one,
/// which is the rotation doing its job.
pub fn score(kit: &Kit, day: Warmth, rain: f64, worn_recently: bool) -> i32 {
    let mut s = 3 - (kit.warm as i32 - day as i32).abs();
    if rain >= 50.0 && !kit.rain_ok {
        s -= 3;
    }
    if worn_recently {
        s -= 4;
    }
    s
}

/// Best-first, and stable inside a tie so the shelf order doesn't shuffle between asks.
pub fn rank(kits: &[Kit], day: Warmth, rain: f64, worn: &std::collections::HashSet<String>) -> Vec<Kit> {
    let mut scored: Vec<(i32, usize, Kit)> = kits
        .iter()
        .enumerate()
        .map(|(i, k)| (score(k, day, rain, worn.contains(&key(&k.name))), i, k.clone()))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, k)| k).collect()
}

/// Names are his; matching is ours: lowercase, and the wearers of the ledger speak the same way.
fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// "a, b and c" — how he said the kit, so an auto-name reads aloud like one.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Store file -> kits. A missing or unreadable file is an empty shelf, not an error — same law
/// as a missing file; his words rebuild it either way. A file that is there but won't parse is
/// different: his kit list is inside it, mangled. Read it as empty (the shelf still works),
/// remember it, and let the next write move the mangled copy aside first rather than replacing
/// it — one warn line is not a fair warning for a bedroom mirror.
pub fn load(file: &Path) -> Vec<Kit> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<Kit>>(&text) {
        Ok(kits) => kits,
        Err(e) => {
            tracing::warn!("outfits file {} is unreadable ({e}); starting from an empty shelf", file.display());
            CORRUPT.lock().unwrap().insert(file.to_path_buf());
            Vec::new()
        }
    }
}

/// Store files read this process found unparseable. Cleared once one has been rescued.
static CORRUPT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

fn forget_corrupt(file: &Path) {
    CORRUPT.lock().unwrap().remove(file);
}

/// Whether the last read of this file found it there-but-unparseable.
fn is_corrupt(file: &Path) -> bool {
    CORRUPT.lock().unwrap().contains(file)
}

/// What to say when the shelf reads empty but the file is only mangled: his kits are inside it,
/// so "you haven't saved any" would be a lie and a discouragement to re-ask.
fn empty_shelf_line(file: &Path) -> String {
    if is_corrupt(file) {
        "Your outfits file couldn't be read — your kits are still inside it, I just can't show them. Name me new ones and I'll start a fresh shelf; your old file never gets written over.".into()
    } else {
        "You haven't saved any outfits yet. Name me one — \"add the navy hoodie, grey joggers and beanie to my outfits\" — and I'll keep it for mornings like this.".into()
    }
}

fn save(file: &Path, kits: &[Kit]) -> anyhow::Result<()> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if CORRUPT.lock().unwrap().contains(file) {
        // his words go in; the mangled file stays as outfits.json.bad
        let aside = file.with_extension("json.bad");
        match std::fs::rename(file, &aside) {
            Ok(()) => {
                tracing::warn!("moved the unreadable outfits file aside to {}", aside.display());
            }
            // it vanished between the read and this write; there's nothing to rescue
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => anyhow::bail!(
                "your saved outfits file is unreadable and couldn't be set aside to keep it ({e}); fix or move {} before adding outfits",
                file.display()
            ),
        }
        forget_corrupt(file);
    }
    let tmp = file.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(kits).map_err(|e| anyhow::anyhow!("encoding the outfits file: {e}"))?;
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", file.display()))?;
    std::fs::rename(&tmp, file).with_context(|| format!("saving {}", file.display()))
}

/// The worn ledger is one `YYYY-MM-DD\tname` line per wearing, beside the store file.
fn worn_file(store_file: &Path) -> PathBuf {
    store_file.with_extension("worn")
}

/// Names worn within `REST_DAYS` of `today`. Unreadable lines are skipped, not fatal.
pub fn worn_recent(text: &str, today: chrono::NaiveDate) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for line in text.lines() {
        let Some((date, name)) = line.split_once('\t') else { continue };
        let Ok(when) = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") else { continue };
        if (today - when).num_days() < REST_DAYS {
            out.insert(key(name));
        }
    }
    out
}

/// Appends a wearing and prunes anything older than the rest window plus a week, so the ledger
/// stays a few lines even after years of getting dressed.
pub fn record_worn(file: &Path, name: &str, today: chrono::NaiveDate) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut kept: Vec<String> = text
        .lines()
        .filter(|l| {
            l.split_once('\t')
                .and_then(|(d, _)| chrono::NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok())
                .is_none_or(|when| (today - when).num_days() < REST_DAYS + 7)
        })
        .map(str::to_string)
        .collect();
    kept.push(format!("{today}\t{}", key(name)));
    std::fs::write(file, kept.join("\n") + "\n").with_context(|| format!("writing {}", file.display()))
}

/// Case-insensitive by name, exact first, then either way round. None when nothing matches;
/// Err words when several do, so the model asks instead of guessing.
pub fn find<'a>(kits: &'a [Kit], asked: &str) -> anyhow::Result<&'a Kit> {
    let wanted = key(asked);
    anyhow::ensure!(!wanted.is_empty(), "name the outfit");
    if let Some(kit) = kits.iter().find(|k| key(&k.name) == wanted) {
        return Ok(kit);
    }
    let hits: Vec<&Kit> =
        kits.iter().filter(|k| key(&k.name).contains(&wanted) || wanted.contains(&key(&k.name))).collect();
    match hits.as_slice() {
        [one] => Ok(one),
        [] => anyhow::bail!("no saved outfit matches {asked:?}"),
        many => anyhow::bail!(
            "more than one outfit matches {asked:?}: {}",
            many.iter().map(|k| k.name.as_str()).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Rows for the glass: one line per kit, the items themselves (that's what he's choosing),
/// warmth as the small word on the right.
pub fn rows(kits: &[Kit]) -> Vec<Value> {
    kits.iter().map(|k| json!({"text": k.items.join(", "), "value": k.warm.words()})).collect()
}

/// The list widget on the glass, like Eats' dinner board: put it, then ask for it full screen.
/// Twelve rows is the widget's hard cap; a longer shelf gets a spoken count, not a cut-off list.
fn show(label: &str, kits: &[Kit], hub: &crate::hub::Hub, widgets: &crate::widgets::Widgets) -> anyhow::Result<()> {
    let widget = json!({
        "kind": "list", "label": label, "icon": "person-check", "size": "wide",
        "ttl": 300, "tier": "ambient", "items": rows(&kits.iter().take(12).cloned().collect::<Vec<_>>()),
    });
    let incoming = serde_json::from_value(widget)?;
    widgets.put("outfits", "picks", incoming).map_err(anyhow::Error::msg)?;
    hub.send(json!({"t": "show", "scene": "widget", "target": "sender/outfits/picks"}));
    Ok(())
}

/// Suggest's weather facts, straight off the report — nothing here is invented from thin air.
pub struct DayOutlook {
    pub feels: i64,
    pub sky: &'static str,
    pub rain: f64,
    /// Tomorrow's pick speaks of tomorrow, not of the room he's standing in.
    pub tomorrow: bool,
}

fn outlook(report: &weather::Report, when: &str) -> DayOutlook {
    if when == "tomorrow" {
        // getting-dressed warm, not the overnight low: the midpoint of the day ahead
        DayOutlook {
            feels: ((report.tomorrow.hi + report.tomorrow.lo) / 2.0).round() as i64,
            sky: weather::describe(report.tomorrow.code, true).0,
            rain: report.tomorrow.rain,
            tomorrow: true,
        }
    } else {
        DayOutlook {
            feels: report.feels.round() as i64,
            sky: weather::describe(report.code, report.is_day).0,
            rain: report.today.rain,
            tomorrow: false,
        }
    }
}

/// Spoken result for a ranked shelf: the top pick named with its weather reason, the rest
/// pointed at the glass. An empty shelf says how to fill it — the store builds by voice.
pub fn spoken(day: &DayOutlook, picks: &[Kit]) -> String {
    if picks.is_empty() {
        return "You haven't saved any outfits yet. Name me one — \"add the navy hoodie, grey joggers and beanie to my outfits\" — and I'll keep it for mornings like this.".into();
    }
    // The sky word already carries the wet when it can ("rainy", "snowy"); the percent is only
    // said on a dry-looking sky that still forecasts water — never "snowy, with rain likely".
    let wet = day.rain >= 50.0 && !matches!(day.sky, "rainy" | "drizzly" | "snowy" | "stormy");
    let lead = if day.tomorrow {
        format!("Tomorrow looks like {} degrees, {}{}", day.feels, day.sky, if wet { ", with rain likely" } else { "" })
    } else {
        format!("It feels like {} degrees out, {}{}", day.feels, day.sky, if wet { ", with rain likely" } else { "" })
    };
    let top = &picks[0];
    let fit = if (top.warm as i32 - band(day.feels as f64) as i32).abs() >= 2 {
        format!("Nothing you've saved truly fits, but the closest is {}.", top.name)
    } else {
        format!("I'd go with {}.", top.name)
    };
    let rest = match picks.len() - 1 {
        0 => String::new(),
        1 => "One more pick is on the glass.".into(),
        n => format!("{n} more picks are on the glass."),
    };
    format!("{lead}. {fit} {rest}").trim_end().to_string()
}

/// suggest: read the shelf, rank it against the day, show the top three, speak the reason.
pub fn suggest(
    report: &weather::Report,
    when: &str,
    hub: &crate::hub::Hub,
    widgets: &crate::widgets::Widgets,
) -> anyhow::Result<String> {
    let file = store()?;
    let day = outlook(report, when);
    suggest_at(&file, &day, hub, widgets)
}

/// suggest's body on a named shelf file, so the weather-to-pick path is testable without the
/// store global or the weather service.
pub fn suggest_at(
    file: &Path,
    day: &DayOutlook,
    hub: &crate::hub::Hub,
    widgets: &crate::widgets::Widgets,
) -> anyhow::Result<String> {
    let kits = load(file);
    if kits.is_empty() {
        return Ok(empty_shelf_line(file));
    }
    let worn = std::fs::read_to_string(worn_file(file))
        .map(|t| worn_recent(&t, Local::now().date_naive()))
        .unwrap_or_default();
    let ranked = rank(&kits, band(day.feels as f64), day.rain, &worn);
    let picks: Vec<Kit> = ranked.into_iter().take(3).collect();
    show("Outfit picks", &picks, hub, widgets)?;
    Ok(spoken(day, &picks))
}

/// The wardrobe writes and the plain reads. Returns the spoken line; Err text goes to the model
/// to turn into a question, never onto the glass.
pub fn act(action: &str, args: &Value) -> anyhow::Result<String> {
    act_at(&store()?, action, args)
}

/// act's body on a named shelf file, so the writes are testable without the store global.
pub fn act_at(file: &Path, action: &str, args: &Value) -> anyhow::Result<String> {
    let mut kits = load(file);
    let text = |key: &str| args[key].as_str().unwrap_or_default().trim().to_string();
    match action {
        "add" => {
            let items: Vec<String> = args["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            anyhow::ensure!(!items.is_empty(), "say what's in the outfit");
            let warm = args["warm"]
                .as_str()
                .and_then(Warmth::parse)
                .context("say how warm it is: light, mid, warm or heavy")?;
            let named = !text("name").is_empty();
            let name = if named {
                text("name")
            } else {
                // no name spoken: the items ARE the name, in natural speech — the glass rows show
                // items and the replies speak the name, so it must read aloud as an outfit, not
                // as "first item and N more" (the "2 more" collided with "2 more picks" on air)
                and_list(&items)
            };
            let rain_ok = args["rain_ok"].as_bool().unwrap_or(true);
            let kit = Kit { name, items, warm, rain_ok };
            if let Some(existing) = kits.iter_mut().position(|k| key(&k.name) == key(&kit.name)) {
                kits[existing] = kit.clone();
            } else {
                kits.push(kit.clone());
            }
            save(file, &kits)?;
            let saved = if named {
                format!(
                    "Saved {}: {}, {}{}.",
                    kit.name,
                    kit.items.join(", "),
                    kit.warm.words(),
                    if kit.rain_ok { "" } else { ", not for rain" }
                )
            } else {
                // the name already IS the items; saying both reads as a stutter
                format!("Saved: {}, {}{}.", kit.name, kit.warm.words(), if kit.rain_ok { "" } else { ", not for rain" })
            };
            Ok(saved)
        }
        "remove" => {
            let kit = find(&kits, &text("name"))?.clone();
            kits.retain(|k| k != &kit);
            save(file, &kits)?;
            Ok(format!("Took {} off your outfits.", kit.name))
        }
        "wore" => {
            let kit = find(&kits, &text("name"))?.clone();
            record_worn(&worn_file(file), &kit.name, Local::now().date_naive())?;
            // the name goes in the ledger, not back at him: he just said it, and an item-list
            // name followed by "rests" reads like a grammar mistake on air
            Ok("Noted — I'll rest that kit for a few days and point you at something else next time.".into())
        }
        other => anyhow::bail!("unknown outfit action {other:?}"),
    }
}

/// list's view: the whole shelf, newest saved last like the file reads. An empty shelf is an
/// answer, not an error — the store builds by voice.
pub fn list(hub: &crate::hub::Hub, widgets: &crate::widgets::Widgets) -> anyhow::Result<String> {
    let file = store()?;
    let kits = load(&file);
    if kits.is_empty() {
        return Ok(empty_shelf_line(&file));
    }
    show("Your outfits", &kits, hub, widgets)?;
    let n = kits.len();
    Ok(format!("You've got {n} outfit{} saved.", if n == 1 { "" } else { "s" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit(name: &str, warm: Warmth, rain_ok: bool) -> Kit {
        Kit { name: name.into(), items: vec![format!("{name} things")], warm, rain_ok }
    }

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("glass-outfits-{tag}-{}.json", std::process::id()))
    }

    #[test]
    fn bands_read_as_dry_winters() {
        assert_eq!(band(12.0), Warmth::Heavy);
        assert_eq!(band(31.9), Warmth::Heavy);
        assert_eq!(band(32.0), Warmth::Warm);
        assert_eq!(band(49.9), Warmth::Warm);
        assert_eq!(band(50.0), Warmth::Mid);
        assert_eq!(band(64.9), Warmth::Mid);
        assert_eq!(band(65.0), Warmth::Light);
    }

    #[test]
    fn fit_is_distance_and_rain_and_rest() {
        let exact = kit("wool coat kit", Warmth::Heavy, true);
        let mid = kit("fleece kit", Warmth::Mid, true);
        let dress = kit("linen kit", Warmth::Light, false);
        // exact beats one-off, which beats two-off; rain docks the linen kit hardest
        assert!(score(&exact, Warmth::Heavy, 0.0, false) > score(&mid, Warmth::Heavy, 0.0, false));
        assert!(score(&mid, Warmth::Heavy, 0.0, false) > score(&dress, Warmth::Heavy, 0.0, false));
        assert_eq!(score(&dress, Warmth::Heavy, 80.0, false), score(&dress, Warmth::Heavy, 0.0, false) - 3);
        // a recently worn favourite sinks below an unfit-but-rested kit: the rotation wins
        assert!(score(&exact, Warmth::Heavy, 0.0, true) < score(&dress, Warmth::Heavy, 0.0, false));
    }

    #[test]
    fn rank_is_best_first_and_stable() {
        let kits =
            vec![kit("a mid", Warmth::Mid, true), kit("b warm", Warmth::Warm, true), kit("c warm", Warmth::Warm, true)];
        let ranked = rank(&kits, Warmth::Warm, 10.0, &std::collections::HashSet::new());
        assert_eq!(ranked.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec!["b warm", "c warm", "a mid"]);
    }

    #[test]
    fn rain_days_prefer_the_rain_ok_kit() {
        let good = kit("boots kit", Warmth::Warm, true);
        let suede = kit("suede kit", Warmth::Warm, false);
        let ranked = rank(&[suede, good.clone()], Warmth::Warm, 90.0, &std::collections::HashSet::new());
        assert_eq!(ranked[0], good);
    }

    #[test]
    fn worn_ledger_keeps_the_rest_window() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let text = "2026-12-03\twool coat kit\n2026-12-01\tfleece kit\n2026-11-20\tsuede kit\ngarbage line\n";
        let worn = worn_recent(text, today);
        assert!(worn.contains("wool coat kit")); // yesterday: resting
        assert!(!worn.contains("fleece kit")); // three days back: rested enough
        assert!(!worn.contains("suede kit"));
        assert_eq!(worn.len(), 1); // the garbage line skipped, not fatal
    }

    #[test]
    fn store_round_trips_and_missing_is_empty() {
        let file = scratch("roundtrip");
        let _ = std::fs::remove_file(&file);
        assert!(load(&file).is_empty());
        let kits = vec![kit("wool coat kit", Warmth::Heavy, true)];
        save(&file, &kits).unwrap();
        assert_eq!(load(&file), kits);
        std::fs::write(&file, "{ not json").unwrap();
        assert!(load(&file).is_empty()); // corrupt reads as empty, loudly in the log…
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json"); // …and stays put
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_unnamed_add_keeps_every_item_it_named() {
        // the glass rows show items, not names: the hoodie must survive becoming the name
        let file = scratch("unnamed");
        let _ = std::fs::remove_file(&file);
        act_at(&file, "add", &json!({"items":["navy hoodie","grey joggers","beanie"],"warm":"warm"})).unwrap();
        let kits = load(&file);
        assert_eq!(kits[0].name, "navy hoodie, grey joggers and beanie");
        assert_eq!(kits[0].items, vec!["navy hoodie", "grey joggers", "beanie"]);
        // the name is spoken around ("I'll wear the navy hoodie" -> model passes the partial)
        // and either-way-round matching still finds the kit
        assert_eq!(find(&kits, "navy hoodie").unwrap().name, kits[0].name);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_mangled_file_admits_it_instead_of_claiming_emptiness() {
        let file = scratch("honest");
        let _ = std::fs::remove_file(&file);
        std::fs::write(&file, "{ not json").unwrap();
        assert!(load(&file).is_empty());
        assert!(empty_shelf_line(&file).contains("couldn't be read")); // his kits are not "gone"
        let _ = std::fs::remove_file(&file);
        forget_corrupt(&file);
        assert!(empty_shelf_line(&file).contains("haven't saved any")); // a true empty shelf
    }

    #[test]
    fn corrupt_file_survives_the_next_add() {
        let file = scratch("rescue");
        let aside = file.with_extension("json.bad");
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&aside);
        std::fs::write(&file, "{ not json").unwrap();
        act_at(&file, "add", &json!({"items":["fleece"],"warm":"mid","name":"fleece kit"})).unwrap();
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ not json"); // mangled words kept
        assert_eq!(load(&file).len(), 1); // and the shelf still took the new kit
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&aside);
    }

    #[test]
    fn tomorrow_speaks_of_tomorrow() {
        let day = DayOutlook { feels: 41, sky: "cloudy", rain: 10.0, tomorrow: true };
        let picks = vec![kit("Fleece Kit", Warmth::Mid, true)];
        let line = spoken(&day, &picks);
        assert!(line.starts_with("Tomorrow looks like 41 degrees"));
        assert!(!line.contains("feels like"), "the room isn't tomorrow: {line}");
    }

    #[test]
    fn wore_records_and_prunes() {
        let file = scratch("worn");
        let worn = worn_file(&file);
        let _ = std::fs::remove_file(&worn);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        std::fs::write(&worn, "2026-10-01\told kit\n").unwrap();
        record_worn(&worn, "Wool Coat Kit", today).unwrap();
        let text = std::fs::read_to_string(&worn).unwrap();
        assert!(text.contains("2026-12-04\twool coat kit")); // the name lands keyed
        assert!(!text.contains("old kit")); // long past the window, pruned
        let _ = std::fs::remove_file(&worn);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn find_is_exact_then_either_way_round() {
        let kits = vec![kit("Navy Hoodie Kit", Warmth::Warm, true), kit("gym kit", Warmth::Light, false)];
        assert_eq!(find(&kits, "navy hoodie kit").unwrap().name, "Navy Hoodie Kit");
        // spoken around the edges ("the ... kit, please") still lands on it either way round
        assert_eq!(find(&kits, "hoodie").unwrap().name, "Navy Hoodie Kit");
        assert!(find(&kits, "socks").is_err());
    }

    #[test]
    fn two_matches_ask_instead_of_guessing() {
        let kits = vec![kit("grey kit", Warmth::Warm, true), kit("grey suit", Warmth::Mid, true)];
        let err = find(&kits, "grey").unwrap_err().to_string();
        assert!(err.contains("grey kit") && err.contains("grey suit"));
    }

    #[test]
    fn empty_shelf_tells_how_to_fill_it() {
        let day = DayOutlook { feels: 28, sky: "snowy", rain: 60.0, tomorrow: false };
        let line = spoken(&day, &[]);
        assert!(line.contains("haven't saved any outfits"));
        assert!(line.contains("add the navy hoodie"));
    }

    #[test]
    fn spoken_claims_only_what_the_shelf_holds() {
        let day = DayOutlook { feels: 28, sky: "overcast", rain: 60.0, tomorrow: false };
        let picks = vec![kit("Wool Coat Kit", Warmth::Heavy, true)];
        let line = spoken(&day, &picks);
        assert!(line.contains("28 degrees") && line.contains("overcast") && line.contains("rain likely"));
        assert!(line.contains("Wool Coat Kit") && !line.contains("more picks"));
        let three = vec![picks[0].clone(), picks[0].clone(), picks[0].clone()];
        let line3 = spoken(&day, &three);
        assert_eq!(
            line3,
            "It feels like 28 degrees out, overcast, with rain likely. I'd go with Wool Coat Kit. 2 more picks are on the glass."
        );
        assert!(!line3.contains(".1") && !line3.contains(".2"), "sentences must not run together: {line3}");
        // a sky that already says the wet never hears it twice
        let snow = DayOutlook { feels: 28, sky: "snowy", rain: 90.0, tomorrow: false };
        assert!(!spoken(&snow, &picks).contains("rain likely"));
        // a shelf too thin for the day says "closest", never "perfect"
        let too_light = vec![kit("Linen Kit", Warmth::Light, false)];
        assert!(spoken(&day, &too_light).contains("Nothing you've saved truly fits"));
    }

    #[test]
    fn rows_show_the_items_and_warmth() {
        let kit = Kit {
            name: "Navy Hoodie Kit".into(),
            items: vec!["navy hoodie".into(), "grey joggers".into()],
            warm: Warmth::Warm,
            rain_ok: true,
        };
        let rows = rows(&[kit]);
        assert_eq!(rows[0]["text"], "navy hoodie, grey joggers");
        assert_eq!(rows[0]["value"], "warm");
    }
}
