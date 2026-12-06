//! What she can do, from abilities.toml: examples for display hints and the summary in her prompt so she
//! can answer "can you...?" from the same list. Re-read on every use, so it can be edited live.
//! `cargo test` checks that every example actually works (see `eval.rs`).

use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    pub name: String,
    pub examples: Vec<String>,
    #[serde(default)]
    pub more: Vec<String>,
    /// The plugin this group is about (plugin.rs): a mirror without it doesn't offer the group,
    /// in its hints or prompt. Unset: the core, always there.
    #[serde(default)]
    pub plugin: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Catalog {
    #[serde(default, rename = "group")]
    pub groups: Vec<Group>,
}

/// The catalog at `path`, or the shipped one if it's missing or broken, less the groups for plugins
/// this mirror doesn't have.
pub fn load(path: Option<&Path>) -> Catalog {
    installed(load_all(path), |p| crate::plugin::registry().has(p))
}

/// The groups for the core and for the plugins `has` says are here.
fn installed(mut catalog: Catalog, has: impl Fn(&str) -> bool) -> Catalog {
    catalog.groups.retain(|g| g.plugin.as_deref().is_none_or(&has));
    catalog
}

fn load_all(path: Option<&Path>) -> Catalog {
    let shipped = || toml::from_str(include_str!("../abilities.toml")).expect("the shipped abilities.toml parses");
    let Some(path) = path else { return shipped() };
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|t| Ok(toml::from_str::<Catalog>(&t)?))
    };
    let mut catalog = match read(path) {
        Ok(c) if !c.groups.is_empty() => c,
        Ok(_) => shipped(),
        Err(e) => {
            tracing::warn!("{}: {e}; using the built-in abilities", path.display());
            shipped()
        }
    };
    // a household checkout's own groups (its plugins'), after the repo's (household.md)
    let household = path.parent().unwrap_or(Path::new(".")).join("../household/abilities.toml");
    if household.exists() {
        match read(&household) {
            Ok(c) => catalog.groups.extend(c.groups),
            Err(e) => tracing::warn!("{}: {e}; left out", household.display()),
        }
    }
    catalog
}

impl Catalog {
    /// Publish the ambient voice-command hints.
    pub fn hints(&self, wake: &str, ambient_tips: bool) -> Value {
        json!({"t": "abilities", "wake": wake, "tips": ambient_tips,
            "examples": self.all_examples().collect::<Vec<_>>()})
    }

    /// For her prompt, so "can you...?" gets an honest answer from the same list.
    pub fn prompt_block(&self) -> String {
        // the areas only: every example (about 2,800 characters) went with every turn, and the tools
        // already say what each does
        format!(
            "What you can do, by area (when asked \"can you...?\" or \"what can you do?\", answer briefly \
            from your tools): {}.\n",
            self.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
        )
    }

    /// Every example, for checking that they all work.
    pub fn all_examples(&self) -> impl Iterator<Item = &str> {
        self.groups.iter().flat_map(|g| g.examples.iter().chain(&g.more)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_for_an_absent_plugin_is_omitted() {
        let shipped = load_all(None);
        let all = shipped.groups.len();
        let without = installed(shipped, |p| p != "sonos" && p != "eats");
        let names: Vec<&str> = without.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names.len(), all - 2);
        assert!(!names.contains(&"Music") && !names.contains(&"Dinner & groceries"));
        assert!(names.contains(&"Time & timers"), "the core's groups stay");
    }

    #[test]
    fn hints_and_prompt_include_available_commands() {
        let catalog = load(None);
        assert!(catalog.hints("mirror", true)["examples"].as_array().unwrap().iter().any(|e| e == "Got it"));
        assert!(catalog.prompt_block().contains("Hermes"));
    }
}
