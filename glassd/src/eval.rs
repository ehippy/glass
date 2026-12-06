//! Regression cases built from real turns (the turn logs): what was said, where it should go,
//! and for the model, which tools it must call. They live in `evals/turns.toml`.
//!
//! - Routes (wake word, relay, rule, model) are deterministic and checked by `cargo test`
//!   against the shipped glassd.toml and rules.toml.
//! - Tool choice needs the model: `glassd eval model [words]` runs those cases (or just the ones
//!   whose text contains the words) through the real model, with tools that only record what was
//!   called. Every case is a chat request to the model server, so run it when model behavior is
//!   what changed, and narrow it to the cases that matter.
//! - `glassd eval harvest` prints logged utterances that aren't cases yet, routed as they would
//!   be today, ready to review and paste in.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::config::Config;
use crate::relay::{self, Intent};
use crate::voice::{self, Route};
use crate::{agent, lemonade};

#[derive(Debug, Deserialize)]
pub struct Case {
    /// What was said, as transcribed (wake word and all).
    pub say: String,
    /// "wake", "model", "rule: <the rule's first phrase>", "timer: <seconds>s [label]",
    /// "relay: send <agent>", "relay: read <agent>" or "relay: clarify".
    pub route: String,
    /// Who "him"/"her" means at the time, if anyone.
    #[serde(default)]
    pub referent: Option<String>,
    /// For model cases: tools she must call ([] = none). Unset = not checked.
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    /// Heard without her name, during the follow-up window (voice::overheard_text).
    #[serde(default)]
    pub overheard: bool,
    /// What she said just before, for follow-ups that only make sense after it.
    #[serde(default)]
    pub after: Option<String>,
    /// For overheard model cases: whether she should stay out of it. Unset = not checked.
    #[serde(default)]
    pub not_for_me: Option<bool>,
}

#[derive(Deserialize)]
struct Cases {
    #[serde(rename = "case")]
    cases: Vec<Case>,
}

pub fn cases_file(cfg: &Config) -> PathBuf {
    cfg.rules_file.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).join("evals/turns.toml")
}

/// The repo's cases and, when there's a household checkout, its own (household/evals.toml), which
/// cover its rules and plugins.
pub fn load_all(cfg: &Config) -> anyhow::Result<Vec<Case>> {
    let mut cases = load(&cases_file(cfg))?;
    let household = cfg.base.join("../household/evals.toml");
    if household.exists() {
        cases.extend(load(&household)?);
    }
    Ok(cases)
}

pub fn load(path: &Path) -> anyhow::Result<Vec<Case>> {
    let text = std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    Ok(toml::from_str::<Cases>(&text).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?.cases)
}

/// The route's name as written in the cases.
pub fn route_name(route: &Route) -> String {
    match route {
        Route::Wake => "wake".into(),
        Route::Model => "model".into(),
        Route::Rule(r) => format!("rule: {}", r.phrases.first().map(String::as_str).unwrap_or("?")),
        Route::Timer { seconds, label } if label.is_empty() => format!("timer: {seconds}s"),
        Route::Timer { seconds, label } => format!("timer: {seconds}s {label}"),
        Route::Relay(Intent::Send(a)) => format!("relay: send {a}"),
        Route::Relay(Intent::Read(a)) => format!("relay: read {a}"),
        Route::Relay(Intent::Clarify) => "relay: clarify".into(),
    }
}

/// Where `say` goes today.
pub fn route_of(cfg: &Config, rules: &[agent::Rule], say: &str, referent: Option<&str>) -> String {
    let said: Vec<String> = voice::words(&voice::without_wake(say, &cfg.wake_words)).collect();
    let directory = relay::Directory::new(&cfg.agents);
    route_name(&voice::route(&said, &directory, referent, rules))
}

/// Cases whose route changed: (case, where it goes now).
pub fn check_routes<'a>(cfg: &Config, cases: &'a [Case]) -> Vec<(&'a Case, String)> {
    let rules = agent::load_rules(cfg.rules_file.as_deref()).rules;
    cases
        .iter()
        .filter_map(|c| {
            let got = route_of(cfg, &rules, &c.say, c.referent.as_deref());
            (got != c.route).then_some((c, got))
        })
        .collect()
}

/// `glassd eval [routes|model|harvest]`.
pub async fn command(cfg: Config, args: &[String]) -> anyhow::Result<()> {
    let path = cases_file(&cfg);
    match args.first().map(String::as_str) {
        Some("harvest") => return harvest(&cfg, &path),
        Some("routes") | Some("model") | None => {}
        Some(other) => anyhow::bail!("unknown eval command {other}; use routes, model or harvest"),
    }
    let cases = load_all(&cfg)?;
    let mut failed = 0;
    if args.first().map(String::as_str) != Some("model") {
        let wrong = check_routes(&cfg, &cases);
        for (c, got) in &wrong {
            println!("ROUTE  {:?}\n       expected {}, goes to {got}", c.say, c.route);
        }
        println!("routes: {}/{} as expected", cases.len() - wrong.len(), cases.len());
        failed += wrong.len();
    }
    if args.first().map(String::as_str) != Some("routes") {
        // `eval model forecast note`: only the cases mentioning those words
        let only = args.get(1..).unwrap_or_default().join(" ").to_lowercase();
        let chosen: Vec<Case> =
            cases.into_iter().filter(|c| only.is_empty() || c.say.to_lowercase().contains(&only)).collect();
        failed += model(&cfg, &chosen).await?;
    }
    if failed > 0 {
        anyhow::bail!("{failed} case(s) failed");
    }
    Ok(())
}

/// Runs the model cases through the real model; returns how many failed.
async fn model(cfg: &Config, cases: &[Case]) -> anyhow::Result<usize> {
    let lemon = lemonade::Lemonade::connect(cfg.lemonade.clone()).await?;
    let hub = crate::hub::Hub::new();
    let scratch = std::env::temp_dir().join(format!("glassd-eval-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let build = |_overheard: bool| {
        let t = agent::Tools::new(
            hub.clone(),
            Default::default(),
            cfg.weather.clone(),
            None,
            None,
            crate::notify::Notifier::new(hub.clone(), None),
            crate::widgets::Widgets::new(hub.clone(), scratch.join("widgets.json")),
        )
        .with_vision(lemon.clone(), cfg.lemonade.vision_model.clone(), cfg.lemonade.vision_detail)
        .dry_run();
        Arc::new(t)
    };
    let system = voice::system_prompt(cfg, "(nothing reported)");
    let (mut run, mut failed) = (0, 0);
    for c in cases.iter().filter(|c| c.route == "model") {
        if c.tools.is_none() && c.not_for_me.is_none() {
            continue;
        }
        run += 1;
        // one fresh Tools per case, gated exactly as production gates a turn
        let tools = build(c.overheard);
        let said = voice::without_wake(&c.say, &cfg.wake_words);
        let said = if c.overheard { voice::overheard_text(&said) } else { said };
        let mut messages = vec![json!({"role": "system", "content": system})];
        if let Some(before) = &c.after {
            messages.push(json!({"role": "assistant", "content": before}));
        }
        messages.push(json!({"role": "user", "content": said}));
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let outcome = voice::agent_loop(lemon.clone(), tools.clone(), messages, lemonade::Sink::Speak(tx)).await;
        drain.abort();
        let out = match outcome {
            Ok(o) => o,
            Err(e) => {
                println!("ERROR  {:?}: {e:#}", c.say);
                failed += 1;
                continue;
            }
        };
        if let Some(expected) = c.not_for_me.filter(|n| *n != out.not_for_me) {
            failed += 1;
            let did =
                if out.not_for_me { "stayed out of it".to_string() } else { format!("answered {:?}", out.spoken) };
            println!(
                "ADDRESSEE  {:?}\n       expected {}, {did}",
                c.say,
                if expected { "not for her" } else { "for her" }
            );
            continue;
        }
        if let Some(expected) = &c.tools {
            let called: BTreeSet<String> =
                out.tools.iter().filter_map(|t| t["name"].as_str().map(str::to_owned)).collect();
            let want: BTreeSet<String> = expected.iter().cloned().collect();
            // every expected tool was called; [] means none may be
            let ok = if want.is_empty() { called.is_empty() } else { want.is_subset(&called) };
            if !ok {
                failed += 1;
                println!("TOOLS  {:?}\n       expected {want:?}, called {called:?}", c.say);
            }
        }
    }
    std::fs::remove_dir_all(scratch).ok();
    println!("model: {}/{run} as expected", run - failed);
    Ok(failed)
}

/// Prints logged utterances that aren't cases yet, as case stubs.
fn harvest(cfg: &Config, path: &Path) -> anyhow::Result<()> {
    let known: BTreeSet<String> =
        load(path).map(|c| c.into_iter().map(|c| c.say.to_lowercase()).collect()).unwrap_or_default();
    let rules = agent::load_rules(cfg.rules_file.as_deref()).rules;
    let dir = cfg.log_dir.clone().ok_or_else(|| anyhow::anyhow!("no log_dir in the config"))?;
    let mut files: Vec<_> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    let mut seen = known;
    println!(
        "# From {}. Check each route and tools before adding it: these are what happened, not what should.",
        dir.display()
    );
    for file in files {
        for line in std::fs::read_to_string(&file)?.lines() {
            let Ok(r) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let Some(say) = r["heard"].as_str() else { continue };
            if matches!(r["path"].as_str(), Some("wake" | "note" | "agent_reply")) || !seen.insert(say.to_lowercase()) {
                continue;
            }
            let tools: Vec<&str> =
                r["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
            let route = route_of(cfg, &rules, say, None);
            let flag = if r["unacted_command"] == true { "  # she didn't act on it" } else { "" };
            println!("\n[[case]]\nsay = {say:?}\nroute = {route:?}{flag}");
            if route == "model" {
                println!("tools = {tools:?}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every abilities.toml example routes
    /// somewhere real, and one that goes to the model has a case here, so `glassd eval model`
    /// checks the model actually does it.
    #[test]
    fn every_ability_example_works() {
        let cfg = Config::load(Some(concat!(env!("CARGO_MANIFEST_DIR"), "/glassd.toml"))).unwrap();
        let cases = load_all(&cfg).unwrap();
        let rules = agent::load_rules(cfg.rules_file.as_deref()).rules;
        let catalog = crate::abilities::load(cfg.abilities_file.as_deref());
        let mut problems = Vec::new();
        for example in catalog.all_examples() {
            let route = route_of(&cfg, &rules, example, None);
            let case = cases.iter().find(|c| c.say.eq_ignore_ascii_case(example));
            if route == "wake" {
                problems.push(format!("{example:?} goes to {route}"));
            } else if route == "model" && case.is_none_or(|c| c.route != "model") {
                problems.push(format!("{example:?} needs the model: add a case to evals/turns.toml"));
            }
        }
        assert!(problems.is_empty(), "abilities.toml:\n{}", problems.join("\n"));
    }

    /// The shipped config, rules and cases: a rules.toml or relay change that reroutes something
    /// she was asked for fails here. The cases are the household's own words, so they need its
    /// plugins: a build without them routes "pause the Sonos" to the model, rightly.
    #[test]
    #[cfg(feature = "household")]
    fn logged_turns_route_as_expected() {
        let cfg = Config::load(Some(concat!(env!("CARGO_MANIFEST_DIR"), "/glassd.toml"))).unwrap();
        let cases = load_all(&cfg).unwrap();
        assert!(cases.len() > 20);
        let wrong: Vec<String> = check_routes(&cfg, &cases)
            .iter()
            .map(|(c, got)| format!("{:?}: expected {}, got {got}", c.say, c.route))
            .collect();
        assert!(wrong.is_empty(), "rerouted:\n{}", wrong.join("\n"));
    }
}
