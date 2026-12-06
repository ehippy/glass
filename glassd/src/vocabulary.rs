//! Speech data from installed plugins, external senders, and household corrections.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub pronunciation: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Correction {
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub pronunciation: Option<String>,
}

type Corrections = BTreeMap<String, BTreeMap<String, Correction>>;
pub type Catalog = BTreeMap<String, Vec<Entry>>;

#[derive(Default)]
struct State {
    external: Catalog,
    corrections: Corrections,
}

#[derive(Clone, Default)]
pub struct Vocabulary {
    state: Arc<Mutex<State>>,
    path: Option<PathBuf>,
}

fn valid_text(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 160 && !text.chars().any(char::is_control)
}

fn validate(aliases: &[String], pronunciation: Option<&str>) -> anyhow::Result<()> {
    anyhow::ensure!(aliases.len() <= 12 && aliases.iter().all(|s| valid_text(s)), "invalid aliases");
    anyhow::ensure!(pronunciation.is_none_or(valid_text), "invalid pronunciation");
    Ok(())
}

impl Vocabulary {
    pub fn load(path: PathBuf) -> anyhow::Result<Self> {
        let corrections = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Corrections::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { state: Arc::new(Mutex::new(State { corrections, ..State::default() })), path: Some(path) })
    }

    pub fn publish(&self, source: &str, entries: Vec<Entry>) -> anyhow::Result<()> {
        anyhow::ensure!(valid_text(source) && entries.len() <= 5_000, "invalid source or too many entries");
        let mut ids = BTreeSet::new();
        for e in &entries {
            anyhow::ensure!(
                valid_text(&e.id) && valid_text(&e.name) && ids.insert(&e.id),
                "invalid or duplicate entry"
            );
            validate(&e.aliases, e.pronunciation.as_deref())?;
        }
        let mut state = self.state.lock().unwrap();
        if entries.is_empty() {
            state.external.remove(source);
        } else {
            anyhow::ensure!(state.external.contains_key(source) || state.external.len() < 32, "too many sources");
            state.external.insert(source.into(), entries);
        }
        Ok(())
    }

    pub fn correct(&self, source: &str, id: &str, correction: Correction) -> anyhow::Result<()> {
        validate(&correction.aliases, correction.pronunciation.as_deref())?;
        anyhow::ensure!(
            self.catalog().get(source).is_some_and(|rows| rows.iter().any(|row| row.id == id)),
            "unknown vocabulary source or item"
        );
        let mut state = self.state.lock().unwrap();
        let mut corrections = state.corrections.clone();
        let rows = corrections.entry(source.into()).or_default();
        if correction.aliases.is_empty() && correction.pronunciation.is_none() {
            rows.remove(id);
        } else {
            rows.insert(id.into(), correction);
        }
        if let Some(path) = &self.path {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&corrections)?)?;
            std::fs::rename(tmp, path)?;
        }
        state.corrections = corrections;
        Ok(())
    }

    pub fn catalog(&self) -> Catalog {
        let mut all = crate::plugin::registry().vocabulary();
        let state = self.state.lock().unwrap();
        for (source, rows) in &state.external {
            all.entry(source.clone()).or_insert_with(|| rows.clone());
        }
        for (source, entries) in &mut all {
            let Some(corrections) = state.corrections.get(source) else { continue };
            for entry in entries {
                if let Some(correction) = corrections.get(&entry.id) {
                    entry.aliases.extend(correction.aliases.iter().cloned());
                    if let Some(pronunciation) = &correction.pronunciation {
                        entry.pronunciation = Some(pronunciation.clone());
                    }
                }
            }
        }
        all
    }
}

pub fn normalize(text: &str) -> String {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn contains(text: &str, phrase: &str) -> bool {
    !phrase.is_empty() && format!(" {text} ").contains(&format!(" {phrase} "))
}

/// `cues`: (source, word) pairs; the word in `context` brings in all of that source's names.
pub fn hint(
    fixed: impl IntoIterator<Item = String>, catalog: &Catalog, context: &str, cues: &[(String, String)],
) -> Option<String> {
    let context = normalize(context);
    let mut names: Vec<String> = fixed.into_iter().filter(|term| valid_text(term)).take(16).collect();
    for (source, rows) in catalog {
        let source_active = contains(&context, &normalize(source))
            || (source == "gamer-backlog" && contains(&context, "backlog"))
            || cues.iter().any(|(s, cue)| s == source && contains(&context, &normalize(cue)));
        let mentioned = rows.iter().filter(|row| contains(&context, &normalize(&row.name)));
        let active = rows.iter().filter(|_| source_active);
        let mut selected = BTreeSet::new();
        names.extend(
            mentioned
                .chain(active)
                .filter(|row| valid_text(&row.name) && selected.insert(&row.id))
                .take(6)
                .map(|row| row.name.clone()),
        );
    }
    let mut seen = BTreeSet::new();
    names.retain(|name| seen.insert(normalize(name)));
    let mut bytes = 0;
    names.retain(|name| {
        bytes += name.len() + 2;
        bytes <= 360
    });
    names.truncate(24);
    (!names.is_empty()).then(|| format!("{}.", names.join(", ")))
}

pub fn resolve<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    let matches = |e: &&Entry| normalize(&e.name) == query || e.aliases.iter().any(|a| normalize(a) == query);
    entries.iter().filter(matches).take(8).collect()
}

/// Near spellings are suggestions. Keep them separate from alias matches so callers can confirm them.
pub fn suggestions<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let query: Vec<char> = normalize(query).chars().take(161).collect();
    let limit = match query.len() {
        5..=8 => 1,
        9..=160 => 2,
        _ => return Vec::new(),
    };
    entries
        .iter()
        .filter(|entry| {
            let name: Vec<char> = normalize(&entry.name).chars().take(161).collect();
            if query.len().abs_diff(name.len()) > limit {
                return false;
            }
            let mut previous: Vec<usize> = (0..=query.len()).collect();
            let mut row = vec![0; previous.len()];
            for (i, name_char) in name.iter().enumerate() {
                row[0] = i + 1;
                for (j, query_char) in query.iter().enumerate() {
                    row[j + 1] =
                        (previous[j] + usize::from(name_char != query_char)).min(previous[j + 1] + 1).min(row[j] + 1);
                }
                if row.iter().all(|cost| *cost > limit) {
                    return false;
                }
                std::mem::swap(&mut previous, &mut row);
            }
            (1..=limit).contains(&previous[query.len()])
        })
        .take(5)
        .collect()
}

pub fn speak(catalog: &Catalog, text: &str) -> String {
    let mut replacements = BTreeMap::new();
    for row in catalog.values().flatten().filter(|row| row.pronunciation.is_some()) {
        let words = normalize(&row.name);
        let pronunciation = row.pronunciation.as_deref();
        replacements
            .entry(words)
            .and_modify(|current| {
                if *current != pronunciation {
                    *current = None;
                }
            })
            .or_insert(pronunciation);
    }
    if replacements.is_empty() {
        return text.into();
    }
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
        } else if let Some(from) = start.take() {
            spans.push((from, i));
        }
    }
    let max_words = replacements.keys().map(|s| s.split_whitespace().count()).max().unwrap_or(0);
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < spans.len() {
        let start = spans[i].0;
        let end = (i + max_words).min(spans.len());
        let found = (i..end).rev().find_map(|j| {
            let end = spans[j].1;
            replacements.get(&normalize(&text[start..end])).copied().flatten().map(|spoken| (j, end, spoken))
        });
        if let Some((j, end, spoken)) = found {
            out.push_str(&text[copied..start]);
            out.push_str(spoken);
            copied = end;
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_catalog_keeps_owner_corrections_across_refresh_and_reload() {
        let path = std::env::temp_dir().join(format!("glass-vocabulary-{}.json", std::process::id()));
        let entries = || {
            vec![Entry {
                id: "1".into(),
                name: "Gufo Two".into(),
                aliases: vec!["Gufo II".into()],
                pronunciation: None,
            }]
        };
        let vocab = Vocabulary::load(path.clone()).unwrap();
        vocab.publish("backlog", entries()).unwrap();
        vocab
            .correct(
                "backlog",
                "1",
                Correction { aliases: vec!["goo foe too".into()], pronunciation: Some("Goofo Two".into()) },
            )
            .unwrap();
        let vocab = Vocabulary::load(path.clone()).unwrap();
        vocab.publish("backlog", entries()).unwrap();
        let catalog = vocab.catalog();
        assert_eq!(resolve(&catalog["backlog"], "goo foe too")[0].id, "1");
        assert_eq!(speak(&catalog, "Gufo two, or Gufo Township?"), "Goofo Two, or Gufo Township?");
        assert_eq!(hint(["Albedo".into()], &catalog, "the backlog", &[]).as_deref(), Some("Albedo, Gufo Two."));
        assert_eq!(hint(["Albedo".into()], &catalog, "weather", &[]).as_deref(), Some("Albedo."));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn alias_collision_returns_each_candidate() {
        let entry = |id: &str| Entry {
            id: id.into(),
            name: format!("Game {id}"),
            aliases: vec!["Game".into()],
            pronunciation: None,
        };
        let entries = [entry("one"), entry("two")];
        assert_eq!(resolve(&entries, "game").len(), 2);
        assert_eq!(resolve(&entries, "Game One")[0].id, "one");
        assert!(resolve(&entries, "Gane One").is_empty());
        assert_eq!(suggestions(&entries, "Gane One")[0].id, "one");
    }
}
