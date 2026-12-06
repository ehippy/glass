//! Readouts from the homelab's Prometheus: each one a PromQL query (or a few) drawn as a quiet
//! widget, listed in readouts.toml and re-read on every poll, so they can be edited live.
//! A readout can stay hidden until something is worth seeing (`show_if`), and move up to the
//! activity tier while something is happening (`busy_if`).
//!
//! ```toml
//! [[readout]]
//! id = "temps"
//! kind = "stat"                 # stat | meter | trend
//! label = "Inside / outside"
//! value = "{inside}° / {outside}°"
//! queries = { inside = "...", outside = "..." }
//! ```
//! Values round to `decimals`; `{name:k}` writes a count as "35", "1.2k" or "390k".
//! A list is rows of `text` and a `value` template (a row whose queries come back empty is
//! left out); a trend draws `query` over the last `range_minutes`; a meter shows `query`
//! between `min` and `max`. Every query should come back as one series.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config;
use crate::widgets::Widgets;

const SOURCE: &str = "prometheus";
/// Points in a trend, oldest first.
const TREND_POINTS: u64 = 30;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readout {
    pub id: String,
    pub kind: Kind,
    pub label: String,
    /// stat: the text, with {name} for each of `queries`, rounded to `decimals`.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub queries: BTreeMap<String, String>,
    /// list: up to five rows, filled from `queries` like a stat's value.
    #[serde(default)]
    pub rows: Vec<Row>,
    /// meter and trend: the one query.
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub decimals: usize,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub min: f64,
    #[serde(default = "hundred")]
    pub max: f64,
    /// trend: how far back, in minutes.
    #[serde(default = "sixty")]
    pub range_minutes: u64,
    /// Shown only while this query comes back non-zero (and not empty). Unset: always.
    #[serde(default)]
    pub show_if: Option<String>,
    /// In the activity tier while this query comes back non-zero; otherwise ambient.
    #[serde(default)]
    pub busy_if: Option<String>,
    #[serde(default)]
    pub size: Option<String>,
    /// A Bootstrap Icons name.
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub text: String,
    pub value: String,
    /// The row's mark turns amber / red when its first number is under these (a battery at 1%).
    #[serde(default)]
    pub warn_below: Option<f64>,
    /// A PromQL query drawn as a small sparkline in the row, over the last `trend_minutes` (180).
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub trend_minutes: Option<u64>,
    #[serde(default)]
    pub error_below: Option<f64>,
}

impl Row {
    /// The list state for this row's value: the first query it names, against its thresholds.
    fn state(&self, values: &BTreeMap<String, f64>) -> Option<&'static str> {
        let name = self.value.split('{').nth(1)?.split(['}', ':']).next()?;
        let v = *values.get(name)?;
        if self.error_below.is_some_and(|t| v < t) {
            Some("error")
        } else if self.warn_below.is_some_and(|t| v < t) {
            Some("warn")
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Stat,
    List,
    Meter,
    Trend,
}

fn hundred() -> f64 {
    100.0
}
fn sixty() -> u64 {
    60
}

#[derive(Deserialize)]
struct File {
    #[serde(default, rename = "readout")]
    readouts: Vec<Readout>,
}

pub fn load(path: &Path) -> anyhow::Result<Vec<Readout>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let file: File = toml::from_str(&text).with_context(|| path.display().to_string())?;
    Ok(file.readouts)
}

/// Polls every readout and keeps its widget current; a readout that fails keeps its last
/// widget until that runs out, and a removed one goes when its widget does.
pub async fn run(cfg: config::Prometheus, widgets: Widgets) {
    if cfg.url.is_empty() {
        return;
    }
    let every = Duration::from_secs(cfg.poll_seconds.max(5));
    let prom = Prom { base: cfg.url.trim_end_matches('/').to_string(), client: reqwest::Client::new() };
    // said once, until it changes: a broken query shouldn't fill the log every poll
    let mut complaint = String::new();
    let mut first = true;
    loop {
        let mut problems = Vec::new();
        let readouts = load(&cfg.readouts_file).unwrap_or_else(|e| {
            problems.push(format!("{e:#}"));
            Vec::new()
        });
        for r in &readouts {
            match poll(&prom, r).await {
                Ok(Some(mut incoming)) => {
                    // a few polls of life: a stalled glassd's readouts don't linger as if current
                    incoming["ttl"] = (every.as_secs() * 4).max(60).into();
                    if let Err(e) = serde_json::from_value(incoming)
                        .map_err(|e| e.to_string())
                        .and_then(|n| widgets.put(SOURCE, &r.id, n))
                    {
                        problems.push(format!("{}: {e}", r.id));
                    }
                }
                Ok(None) => {
                    widgets.delete(SOURCE, &r.id);
                }
                Err(e) => problems.push(format!("{}: {e:#}", r.id)),
            }
        }
        let said = problems.join("; ");
        // the first poll often can't reach the network yet while glassd is starting up
        if said != complaint && !said.is_empty() && !first {
            tracing::warn!("readouts: {said}");
        }
        complaint = said;
        first = false;
        tokio::time::sleep(every).await;
    }
}

/// One readout's widget, or None when it shouldn't show.
async fn poll(prom: &Prom, r: &Readout) -> anyhow::Result<Option<Value>> {
    if let Some(q) = &r.show_if
        && !prom.truthy(q).await?
    {
        return Ok(None);
    }
    let busy = match &r.busy_if {
        Some(q) => prom.truthy(q).await?,
        None => false,
    };
    let mut w = match r.kind {
        Kind::Stat | Kind::List => {
            let mut values = BTreeMap::new();
            for (name, q) in &r.queries {
                if let Some(v) = prom.value(q).await? {
                    values.insert(name.clone(), v);
                }
            }
            if r.kind == Kind::Stat {
                let Some(value) = filled(&r.value, &values, r.decimals) else { return Ok(None) };
                json!({"kind": "stat", "value": value})
            } else {
                // rows without data drop out first, so a list of many possible rows (devices that
                // might need a battery) shows the ones that matter; the shelf shows five, full screen all
                let mut items: Vec<Value> = Vec::new();
                for row in &r.rows {
                    let Some(value) = filled(&row.value, &values, r.decimals) else { continue };
                    let mut item = json!({"text": row.text, "value": value, "state": row.state(&values)});
                    if let Some(q) = &row.trend {
                        let points = prom.range_n(q, row.trend_minutes.unwrap_or(180), 24).await.unwrap_or_default();
                        if points.len() >= 2 {
                            item["points"] = json!(points);
                        }
                    }
                    items.push(item);
                    if items.len() == 12 {
                        break;
                    }
                }
                if items.is_empty() {
                    return Ok(None);
                }
                json!({"kind": "list", "items": items})
            }
        }
        Kind::Meter => {
            let Some(v) = prom.value(&r.query).await? else { return Ok(None) };
            json!({"kind": "meter", "value": v, "min": r.min, "max": r.max, "unit": r.unit})
        }
        Kind::Trend => {
            let points = prom.range(&r.query, r.range_minutes).await?;
            if points.len() < 2 {
                return Ok(None);
            }
            json!({"kind": "trend", "points": points, "unit": r.unit})
        }
    };
    w["label"] = r.label.clone().into();
    w["tier"] = if busy { "activity" } else { "ambient" }.into();
    if let Some(size) = &r.size {
        w["size"] = size.clone().into();
    }
    if let Some(icon) = &r.icon {
        w["icon"] = icon.clone().into();
    }
    Ok(Some(w))
}

/// `template` with each {name} replaced by its value, or {name:k} by a count in thousands
/// ("35", "1.2k", "390k"); None if one has no value.
fn filled(template: &str, values: &BTreeMap<String, f64>, decimals: usize) -> Option<String> {
    let s = values.iter().fold(template.to_string(), |s, (name, v)| {
        s.replace(&format!("{{{name}}}"), &format!("{v:.decimals$}")).replace(&format!("{{{name}:k}}"), &thousands(*v))
    });
    (!s.contains('{')).then_some(s)
}

use crate::widgets::thousands;

struct Prom {
    base: String,
    client: reqwest::Client,
}

impl Prom {
    async fn get(&self, path: &str, params: &[(&str, String)]) -> anyhow::Result<Value> {
        let url = reqwest::Url::parse_with_params(&format!("{}/api/v1/{path}", self.base), params)?;
        let v: Value = self
            .client
            .get(url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .context("reaching prometheus")?
            .json()
            .await?;
        if v["status"] != "success" {
            anyhow::bail!("{}", v["error"].as_str().unwrap_or("query failed"));
        }
        Ok(v["data"]["result"].clone())
    }

    /// The query's one value now, or None when it has no series.
    async fn value(&self, query: &str) -> anyhow::Result<Option<f64>> {
        let result = self.get("query", &[("query", query.to_string())]).await?;
        Ok(first_value(&result))
    }

    async fn truthy(&self, query: &str) -> anyhow::Result<bool> {
        Ok(self.value(query).await?.is_some_and(|v| v != 0.0))
    }

    /// The query over the last `minutes`, as TREND_POINTS evenly spaced values (gaps skipped).
    async fn range(&self, query: &str, minutes: u64) -> anyhow::Result<Vec<f64>> {
        self.range_n(query, minutes, TREND_POINTS).await
    }

    /// The same with `n` points (a row's sparkline takes fewer).
    async fn range_n(&self, query: &str, minutes: u64, n: u64) -> anyhow::Result<Vec<f64>> {
        let end = crate::clock::now_ms() as f64 / 1000.0;
        let span = (minutes.max(2) * 60) as f64;
        let step = (span / (n.max(2) - 1) as f64).max(1.0);
        let result = self
            .get(
                "query_range",
                &[
                    ("query", query.to_string()),
                    ("start", format!("{:.0}", end - span)),
                    ("end", format!("{end:.0}")),
                    ("step", format!("{step:.0}")),
                ],
            )
            .await?;
        Ok(result[0]["values"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p[1].as_str()?.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect())
    }
}

fn first_value(result: &Value) -> Option<f64> {
    result[0]["value"][1].as_str()?.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_readouts_parse() {
        let readouts = load(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/readouts.toml"))).unwrap();
        assert!(readouts.iter().any(|r| r.id == "temps" && r.kind == Kind::Stat));
        for r in &readouts {
            assert!(!r.label.is_empty(), "{}", r.id);
            assert!(r.icon.as_deref().is_none_or(crate::icons::known), "{}: unknown icon", r.id);
            match r.kind {
                Kind::Stat => {
                    for name in r.queries.keys() {
                        assert!(r.value.contains(&format!("{{{name}}}")), "{}: {name}", r.id)
                    }
                }
                Kind::List => assert!((1..=12).contains(&r.rows.len()), "{}", r.id),
                Kind::Meter | Kind::Trend => assert!(!r.query.is_empty(), "{}", r.id),
            }
        }
    }

    #[test]
    fn rows_turn_amber_then_red() {
        let row = Row {
            text: "Kitchen dial".into(),
            value: "{dial}%".into(),
            warn_below: Some(20.0),
            error_below: Some(5.0),
            trend: None,
            trend_minutes: None,
        };
        let at = |v: f64| row.state(&BTreeMap::from([("dial".to_string(), v)]));
        assert_eq!((at(1.0), at(16.0), at(50.0)), (Some("error"), Some("warn"), None));
    }

    #[test]
    fn templates_and_results() {
        let values = BTreeMap::from([("inside".to_string(), 65.4), ("outside".to_string(), 42.8)]);
        assert_eq!(filled("{inside}° / {outside}°", &values, 0).as_deref(), Some("65° / 43°"));
        assert_eq!(filled("{speed} tok/s", &values, 0), None);
        let counts =
            BTreeMap::from([("n".to_string(), 35.6), ("m".to_string(), 1234.0), ("big".to_string(), 390145.0)]);
        assert_eq!(filled("{n:k} / {m:k} / {big:k}", &counts, 0).as_deref(), Some("36 / 1.2k / 390k"));
        assert_eq!(first_value(&json!([{"metric": {}, "value": [1.0, "42.59"]}])), Some(42.59));
        assert_eq!(first_value(&json!([])), None);
        assert_eq!(first_value(&json!([{"value": [1.0, "NaN"]}])), None);
    }
}
