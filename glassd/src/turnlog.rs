//! One JSON line per conversation turn, in logs/turns-YYYY-MM-DD.jsonl, so "she said she did it
//! but didn't" can be checked after the fact: what was heard, which path handled it (a rule or
//! the agent), every tool call with its arguments and result, what she said, and flags like
//! replying to a command without calling any tool. `glassd eval harvest` turns these into
//! regression cases. Days older than `keep_days` are deleted as each new day starts.

use std::io::Write;
use std::path::PathBuf;

use serde_json::Value;

#[derive(Clone)]
pub struct TurnLog {
    dir: PathBuf,
    /// 0 = keep everything.
    keep_days: u32,
}

impl TurnLog {
    pub fn new(dir: PathBuf, keep_days: u32) -> Self {
        Self { dir, keep_days }
    }

    pub fn write(&self, mut record: Value) {
        record["ts"] = crate::clock::local("%Y-%m-%d %H:%M:%S").into();
        let day = crate::clock::local("%Y-%m-%d");
        let path = self.dir.join(format!("turns-{day}.jsonl"));
        if !path.exists() {
            self.prune(&day);
        }
        let result = std::fs::create_dir_all(&self.dir).and_then(|_| {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
            writeln!(f, "{record}")
        });
        if let Err(e) = result {
            tracing::warn!("turn log {}: {e}", path.display());
        }
    }

    /// Deletes day files more than `keep_days` before `today` (YYYY-MM-DD).
    fn prune(&self, today: &str) {
        let Ok(today) = today.parse::<jiff::civil::Date>() else { return };
        if self.keep_days == 0 {
            return;
        }
        let Ok(oldest) = today.checked_sub(jiff::Span::new().days(i64::from(self.keep_days))) else { return };
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            let day = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("turns-")?.strip_suffix(".jsonl")?.parse::<jiff::civil::Date>().ok());
            if day.is_some_and(|d| d < oldest) {
                match std::fs::remove_file(&path) {
                    Ok(()) => tracing::info!("turn log: removed {}", path.display()),
                    Err(e) => tracing::warn!("turn log: couldn't remove {}: {e}", path.display()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_only_old_day_files() {
        let dir = std::env::temp_dir().join(format!("glassd-turnlog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["turns-2026-08-01.jsonl", "turns-2026-09-30.jsonl", "turns-2026-10-24.jsonl", "notes.json"] {
            std::fs::write(dir.join(name), "{}\n").unwrap();
        }
        TurnLog::new(dir.clone(), 30).prune("2026-10-24");
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["notes.json", "turns-2026-09-30.jsonl", "turns-2026-10-24.jsonl"]);
        std::fs::remove_dir_all(dir).ok();
    }
}
