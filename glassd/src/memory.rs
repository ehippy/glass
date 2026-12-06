//! Long-term memory and the soul, both plain Markdown files you can open and edit.
//!
//! memory.md holds facts, one `- ` line each; she adds, edits and forgets them with tools,
//! and every fact goes into her context each turn. SOUL.md is who she is; she only ever
//! appends to its "Adjustments" section, and only when asked to change how she behaves.

use std::path::{Path, PathBuf};

const MEMORY_HEADER: &str = "# Memories\n\n\
    Things she remembers about you and the household, one per line. She adds, edits and\n\
    forgets these herself; edit or delete lines freely.\n\n";
const ADJUSTMENTS: &str = "## Adjustments";

#[derive(Clone)]
pub struct Memory {
    path: PathBuf,
}

impl Memory {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn facts(&self) -> Vec<String> {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        text.lines()
            .filter_map(|l| l.trim().strip_prefix("- ").map(str::trim))
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    /// Rewrites the fact lines, keeping anything else you wrote in the file (header, notes).
    fn save(&self, facts: &[String]) -> anyhow::Result<()> {
        let old = std::fs::read_to_string(&self.path).unwrap_or_else(|_| MEMORY_HEADER.into());
        let mut out: String = old.lines().filter(|l| !l.trim().starts_with("- ")).map(|l| format!("{l}\n")).collect();
        while out.ends_with("\n\n") {
            out.pop();
        }
        if !out.is_empty() {
            out.push('\n');
        }
        for f in facts {
            out.push_str(&format!("- {f}\n"));
        }
        std::fs::write(&self.path, out)?;
        Ok(())
    }

    pub fn remember(&self, fact: &str) -> String {
        let fact = fact.trim().trim_end_matches('.').to_string();
        if fact.is_empty() {
            return "error: nothing to remember".into();
        }
        let mut facts = self.facts();
        if facts.iter().any(|f| f.eq_ignore_ascii_case(&fact)) {
            return "Already remembered.".into();
        }
        facts.push(fact.clone());
        match self.save(&facts) {
            Ok(()) => format!("Remembered: {fact}"),
            Err(e) => format!("error: couldn't save memory ({e})"),
        }
    }

    pub fn forget(&self, which: &str) -> String {
        let mut facts = self.facts();
        match find(&facts, which) {
            Ok(i) => {
                let gone = facts.remove(i);
                match self.save(&facts) {
                    Ok(()) => format!("Forgot: {gone}"),
                    Err(e) => format!("error: couldn't save memory ({e})"),
                }
            }
            Err(e) => e,
        }
    }

    pub fn edit(&self, which: &str, new: &str) -> String {
        let mut facts = self.facts();
        match find(&facts, which) {
            Ok(i) => {
                facts[i] = new.trim().trim_end_matches('.').to_string();
                match self.save(&facts) {
                    Ok(()) => format!("Updated: {}", facts[i]),
                    Err(e) => format!("error: couldn't save memory ({e})"),
                }
            }
            Err(e) => e,
        }
    }

    pub fn list(&self) -> String {
        let facts = self.facts();
        if facts.is_empty() { "Nothing remembered yet.".into() } else { facts.join("\n") }
    }

    /// The block that goes into her system prompt.
    pub fn prompt_block(&self) -> Option<String> {
        let facts = self.facts();
        (!facts.is_empty()).then(|| {
            format!(
                "What you remember about the people here (from memory.md):\n{}",
                facts.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n")
            )
        })
    }
}

/// The one fact `which` refers to: an exact or contained match, else the most words in common.
fn find(facts: &[String], which: &str) -> Result<usize, String> {
    let q = which.trim().to_lowercase();
    if facts.is_empty() {
        return Err("error: there are no memories yet".into());
    }
    if let Some(i) = facts.iter().position(|f| f.to_lowercase() == q) {
        return Ok(i);
    }
    let containing: Vec<usize> = (0..facts.len()).filter(|&i| facts[i].to_lowercase().contains(&q)).collect();
    if containing.len() == 1 {
        return Ok(containing[0]);
    }
    let words = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 2)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let qw = words(&q);
    let (best, score) = facts
        .iter()
        .enumerate()
        .map(|(i, f)| (i, words(f).iter().filter(|w| qw.contains(w)).count()))
        .max_by_key(|&(_, s)| s)
        .unwrap_or((0, 0));
    if score == 0 {
        Err(format!("error: no memory matches \"{which}\". Use list_memories to see the exact wording."))
    } else {
        Ok(best)
    }
}

/// Appends a standing instruction under "## Adjustments" in SOUL.md.
pub fn adjust_soul(path: &Path, change: &str) -> String {
    let change = change.trim();
    if change.is_empty() {
        return "error: no change given".into();
    }
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    if !text.contains(ADJUSTMENTS) {
        if !text.ends_with('\n') && !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("\n{ADJUSTMENTS}\n\nStanding changes you asked for. Delete a line to undo it.\n\n"));
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("- {change}\n"));
    match std::fs::write(path, text) {
        Ok(()) => format!("Saved to your soul: {change}"),
        Err(e) => format!("error: couldn't write {} ({e})", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("glassd-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn remember_edit_forget_round_trip() {
        let m = Memory::new(temp("mem"));
        m.remember("Patrick's favorite tea is genmaicha.");
        m.remember("The cat is named Pickle");
        assert_eq!(m.facts(), vec!["Patrick's favorite tea is genmaicha", "The cat is named Pickle"]);
        assert!(m.edit("tea", "Patrick's favorite tea is hojicha").starts_with("Updated"));
        assert!(m.forget("cat pickle").starts_with("Forgot"));
        assert_eq!(m.facts(), vec!["Patrick's favorite tea is hojicha"]);
        // the header survives rewrites
        assert!(std::fs::read_to_string(&m.path).unwrap().starts_with("# Memories"));
    }

    #[test]
    fn soul_adjustments_append_under_their_heading() {
        let p = temp("soul");
        std::fs::write(&p, "# Soul\n\nBe kind.\n").unwrap();
        adjust_soul(&p, "Use a little more sarcasm");
        adjust_soul(&p, "Call him boss");
        let t = std::fs::read_to_string(&p).unwrap();
        assert_eq!(t.matches(ADJUSTMENTS).count(), 1);
        assert!(t.ends_with("- Use a little more sarcasm\n- Call him boss\n"));
    }
}
