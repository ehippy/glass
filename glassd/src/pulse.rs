//! Pulse supplies quiet play and work readouts; fleet health only asks for space when needed.

use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};

use crate::{config, widgets::Widgets};

const SOURCE: &str = "pulse";

/// A failed request leaves the last readings to expire; section errors remove only their widget.
pub async fn run(cfg: config::Pulse, widgets: Widgets, art: crate::art::Art) {
    if cfg.url.is_empty() {
        return;
    }
    let every = Duration::from_secs(cfg.poll_seconds.max(5));
    let client = reqwest::Client::new();
    let url = format!("{}/api/pulse", cfg.url.trim_end_matches('/'));
    let mut complaint = String::new();
    loop {
        let result = async {
            let snapshot: Value = client
                .get(&url)
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .context("reaching Pulse")?
                .error_for_status()?
                .json()
                .await?;
            let mut problems = Vec::new();
            for (id, incoming) in records(&snapshot, every.as_secs().saturating_mul(3)) {
                // ones not wanted are removed, so turning one off clears it from the glass
                let mut incoming = incoming.filter(|_| cfg.show.iter().any(|s| s == id));
                // a game's cover comes through glassd's own picture cache, never straight from Steam
                if let Some(w) = incoming.as_mut()
                    && let Some(url) =
                        w.as_object_mut().and_then(|o| o.remove("art_url")).and_then(|u| u.as_str().map(String::from))
                    && let Some(path) = art.cache(&url).await
                {
                    w["art"] = path.into();
                }
                if let Some(incoming) = incoming {
                    if let Err(e) = serde_json::from_value(incoming)
                        .map_err(|e| e.to_string())
                        .and_then(|n| widgets.put(SOURCE, id, n))
                    {
                        problems.push(format!("{id}: {e}"));
                    }
                } else {
                    widgets.delete(SOURCE, id);
                }
            }
            anyhow::Ok(problems.join("; "))
        }
        .await;
        let said = result.unwrap_or_else(|e| format!("{e:#}"));
        if said != complaint && !said.is_empty() {
            tracing::warn!("pulse: {said}");
        }
        complaint = said;
        tokio::time::sleep(every).await;
    }
}

/// None means delete, so a recovered fleet or a dead section cannot leave stale widgets behind.
fn records(snapshot: &Value, ttl: u64) -> [(&'static str, Option<Value>); 3] {
    let section = |name: &str, field: &str| {
        snapshot[format!("{name}_error")]
            .is_null()
            .then(|| snapshot[name][field].as_array())
            .flatten()
            .into_iter()
            .flatten()
    };
    let playing = section("play", "recent")
        .filter(|g| g["hours_2wk"].as_f64().is_some_and(|h| h > 0.0) && !text(&g["name"], 12).is_empty())
        .max_by(|a, b| a["hours_2wk"].as_f64().unwrap().total_cmp(&b["hours_2wk"].as_f64().unwrap()))
        // the hours are the big value; the game's name fits the label far better than 12 characters
        .map(|g| {
            json!({"kind": "stat", "value": short(&format!("{:.1} h", g["hours_2wk"].as_f64().unwrap()), 12),
            "label": text(&g["name"], 24), "art_url": g["art"].as_str(),
            "icon": "controller", "tier": "ambient", "ttl": ttl})
        });
    let hot: Vec<Value> = section("work", "repos")
        .filter(|r| r["momentum"] == "hot" && !text(&r["name"], 40).is_empty()).take(3)
        .map(|r| {
            // what it's been about reads as the row; the repo's name is the short value beside it
            let thrust = text(&r["thrust"]["text"], 40);
            if thrust.is_empty() {
                json!({"text": text(&r["name"], 40), "value": short(&format!("{} commits", r["commits_14d"].as_u64().unwrap_or(0)), 12)})
            } else {
                json!({"text": thrust, "value": text(&r["name"], 12)})
            }
        }).collect();
    let thrust = (!hot.is_empty()).then(|| {
        json!({"kind": "list", "label": "Hot repos", "items": hot,
        "icon": "rocket-takeoff", "tier": "ambient", "ttl": ttl})
    });
    let hosts: Vec<Value> = section("fleet", "hosts")
        .filter_map(|h| {
            let mut issues = Vec::new();
            if h["up"] == false {
                issues.push("down".to_string());
            }
            for (field, limit, label) in
                [("temp_c", 80.0, "°C"), ("disk_pct", 90.0, "% disk"), ("mem_pct", 92.0, "% mem")]
            {
                if let Some(v) = h[field].as_f64().filter(|v| *v >= limit) {
                    issues.push(format!("{v:.0}{label}"));
                }
            }
            let name = text(&h["host"], 40);
            (!issues.is_empty() && !name.is_empty()).then(|| {
                json!({"text": name,
            "value": short(&issues.join(", "), 12), "state": if h["up"] == false { "error" } else { "warn" }})
            })
        })
        .take(5)
        .collect();
    let fleet = (!hosts.is_empty()).then(|| {
        json!({"kind": "list", "label": "Fleet", "items": hosts,
        "icon": "hdd-network", "tier": "activity", "ttl": ttl})
    });
    [("playing", playing), ("thrust", thrust), ("fleet", fleet)]
}

fn text(value: &Value, limit: usize) -> String {
    short(value.as_str().unwrap_or_default(), limit)
}

/// Shorten before publishing so the records already fit the display's validation limits.
fn short(value: &str, limit: usize) -> String {
    let clean: String = value.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    if clean.chars().count() <= limit {
        clean.to_string()
    } else {
        format!("{}…", clean.chars().take(limit - 1).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        json!({
            "play": {"recent": [
                {"name": "Old favorite", "hours_2wk": 0, "hours_total": 900, "retro": false},
                {"name": "Portal", "hours_2wk": 1.2, "retro": false},
                {"name": "Super Metroid", "hours_2wk": 3.2, "retro": true, "platform": "SNES"}
            ]}, "play_error": null,
            "work": {"repos": [
                {"name": "cold", "momentum": "warm", "commits_14d": 30},
                {"name": "glass", "momentum": "hot", "commits_14d": 12, "thrust": {"text": "Widgets for the mirror", "at": "2026-11-05"}},
                {"name": "pulse", "momentum": "hot", "commits_14d": 7, "thrust": null}
            ]}, "work_error": null,
            "fleet": {"hosts": [{"host": "nas", "up": true, "temp_c": 55, "disk_pct": 40, "mem_pct": 50}]},
            "fleet_error": null
        })
    }

    #[test]
    fn most_played_and_hot_repos_fit() {
        for icon in ["controller", "rocket-takeoff", "hdd-network"] {
            assert!(crate::icons::known(icon));
        }
        let records = records(&fixture(), 900);
        let playing = records[0].1.as_ref().unwrap();
        assert_eq!(playing["value"], "3.2 h");
        assert_eq!(playing["label"], "Super Metroid");
        let thrust = records[1].1.as_ref().unwrap();
        assert_eq!(thrust["items"].as_array().unwrap().len(), 2);
        assert_eq!(thrust["items"][0]["text"], "Widgets for the mirror");
        assert_eq!(thrust["items"][0]["value"], "glass");
        assert_eq!(thrust["items"][1]["value"], "7 commits");
        for (_, record) in records {
            if let Some(record) = record {
                assert!(crate::icons::known(record["icon"].as_str().unwrap()));
                assert_eq!(record["ttl"], 900);
                assert!(serde_json::from_value::<crate::widgets::Incoming>(record).is_ok());
            }
        }
    }

    #[test]
    fn fleet_only_shows_unhealthy_hosts() {
        let mut snapshot = fixture();
        assert!(records(&snapshot, 900)[2].1.is_none());
        for (field, bad, good) in [
            ("up", json!(false), json!(true)),
            ("temp_c", json!(80), json!(79)),
            ("disk_pct", json!(90), json!(89)),
            ("mem_pct", json!(92), json!(91)),
        ] {
            snapshot["fleet"]["hosts"][0][field] = bad;
            let record = records(&snapshot, 900)[2].1.take().unwrap();
            assert_eq!(record["tier"], "activity");
            assert_eq!(record["items"][0]["text"], "nas");
            snapshot["fleet"]["hosts"][0][field] = good;
            assert!(records(&snapshot, 900)[2].1.is_none());
        }
    }

    #[test]
    fn section_errors_only_drop_their_widget() {
        for (section, index) in [("play", 0), ("work", 1), ("fleet", 2)] {
            let mut snapshot = fixture();
            snapshot["fleet"]["hosts"][0]["up"] = json!(false);
            snapshot[format!("{section}_error")] = json!("unavailable");
            for (i, (_, record)) in records(&snapshot, 900).iter().enumerate() {
                assert_eq!(record.is_none(), i == index);
            }
        }
    }

    #[test]
    fn no_recent_play_and_row_limits() {
        let mut snapshot = fixture();
        snapshot["play"]["recent"] = json!([{ "name": "Portal", "hours_2wk": 0 }]);
        snapshot["work"]["repos"] = json!(vec![json!({"name": "repo", "momentum": "hot"}); 8]);
        snapshot["fleet"]["hosts"] = json!(vec![json!({"host": "host", "up": false}); 8]);
        let records = records(&snapshot, 900);
        assert!(records[0].1.is_none());
        assert_eq!(records[1].1.as_ref().unwrap()["items"].as_array().unwrap().len(), 3);
        assert_eq!(records[2].1.as_ref().unwrap()["items"].as_array().unwrap().len(), 5);
        assert_eq!(short("é".repeat(20).as_str(), 12).chars().count(), 12);
    }

    /// `cargo test pulse_live -- --ignored --nocapture`: the real Pulse, as widgets.
    #[tokio::test]
    #[ignore]
    async fn pulse_live() {
        let snapshot: Value = reqwest::get(format!("{}/api/pulse", std::env::var("PULSE_URL").expect("PULSE_URL: your Pulse"))).await.unwrap().json().await.unwrap();
        for (id, record) in records(&snapshot, 900) {
            println!("{id}: {}", record.map(|r| r.to_string()).unwrap_or("(none)".into()));
        }
    }
}
