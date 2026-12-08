//! The mirror's own changelog: CHANGELOG.md at the repo root, read at call time and read
//! aloud by the whats_new tool ("what's new", "what changed"). Newest day first. The path
//! comes from the caller — the repo root is `web_root` joined like every other config path,
//! because a changelog bullet must go live with its pull request even when the deploy skips
//! the rebuild (review on #61). The copy baked in at build time is the fallback. Spoken text
//! uses full month names — Kokoro reads "Dec" as a word it shouldn't — and the file's bullets
//! carry no trailing punctuation, so joining them with ". " speaks cleanly.

use std::{fs, path::Path};

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The first `max_days` day sections as speakable text, newest first, each day capped at
/// `max_items` bullets. A day counts only once it has its first bullet. `file` is the
/// deployed CHANGELOG.md; when it's missing or misshapen, the baked-in copy speaks.
pub fn recent(file: Option<&Path>, max_days: usize, max_items: usize) -> String {
    let source = match file.and_then(|path| fs::read_to_string(path).ok()) {
        Some(text) if text.lines().any(|l| l.trim_start().starts_with("## ")) => text,
        _ => CHANGELOG.to_string(),
    };
    render(&source, max_days, max_items)
}

fn render(src: &str, max_days: usize, max_items: usize) -> String {
    let mut days: Vec<(String, Vec<String>)> = Vec::new();
    // a heading waits for its first bullet before it counts as a day (review on #61)
    let mut pending: Option<String> = None;
    for line in src.lines() {
        let line = line.trim();
        if let Some(date) = line.strip_prefix("## ") {
            if days.len() >= max_days {
                break;
            }
            pending = Some(spoken_date(date));
        } else if let Some(item) = line.strip_prefix("- ") {
            if item.is_empty() {
                continue;
            }
            if let Some(date) = pending.take() {
                days.push((date, Vec::new()));
            }
            if let Some((_, items)) = days.last_mut() {
                items.push(item.to_string());
            }
        }
    }
    if days.is_empty() {
        return "The changelog is empty right now.".into();
    }
    let mut out = String::from("What's new on the glass. ");
    for (date, items) in days {
        out.push_str(&format!("{date}: {}. ", items.into_iter().take(max_items).collect::<Vec<_>>().join(". ")));
    }
    out
}

/// "2026-12-04" becomes "December 4"; anything else is spoken as written.
fn spoken_date(date: &str) -> String {
    let parts: Vec<&str> = date.split('-').collect();
    match (parts.get(1).and_then(|m| m.parse::<usize>().ok()), parts.get(2).and_then(|d| d.parse::<usize>().ok())) {
        (Some(m), Some(d)) if (1..=12).contains(&m) => format!("{} {}", MONTHS[m - 1], d),
        _ => date.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings() -> Vec<String> {
        CHANGELOG.lines().filter_map(|l| l.trim().strip_prefix("## ")).map(|d| d.trim().to_string()).collect()
    }

    #[test]
    fn speaks_the_newest_days_only() {
        let h = headings();
        assert!(h.len() >= 2, "the bundled changelog should hold at least two days");
        let one = recent(None, 1, 3);
        assert!(one.starts_with("What's new on the glass."));
        assert!(one.contains(&spoken_date(&h[0])), "newest day speaks: {one}");
        assert!(!one.contains(&format!("{}:", spoken_date(&h[1]))), "older days stay silent: {one}");
    }

    #[test]
    fn a_live_file_beats_the_baked_in_copy() {
        let dir = std::env::temp_dir().join(format!("glass-changelog-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("CHANGELOG.md");
        fs::write(&path, "# Changelog\n\n## 2026-12-04\n- the wardrobe speaks\n").unwrap();
        let spoken = recent(Some(&path), 3, 3);
        assert_eq!(spoken, "What's new on the glass. December 4: the wardrobe speaks. ");
        // a file that isn't a changelog doesn't hijack the voice
        fs::write(&path, "just some readme").unwrap();
        // (compared to the baked-in copy itself: a word from an old day ages out as new days land)
        assert_eq!(recent(Some(&path), 3, 3), recent(None, 3, 3), "falls back to the baked-in copy");
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn an_empty_heading_crowds_nothing_out() {
        // the newest day has no bullets yet: the first day WITH bullets still speaks
        let spoken = render("x\n## 2026-12-05\n## 2026-12-04\n- camera answers\n", 1, 3);
        assert!(spoken.contains("December 4: camera answers."), "{spoken}");
    }

    #[test]
    fn dates_speak_as_full_months() {
        assert_eq!(spoken_date("2026-12-04"), "December 4");
        assert_eq!(spoken_date("2026-01-08"), "January 8");
        assert_eq!(spoken_date("someday"), "someday");
    }

    #[test]
    fn caps_items_per_day() {
        let spoken = render("## 2026-12-04\n- one\n- two\n- three\n", 2, 2);
        assert_eq!(spoken, "What's new on the glass. December 4: one. two. ");
    }

    #[test]
    fn empty_source_speaks_an_empty_changelog() {
        assert_eq!(render("nothing here", 3, 3), "The changelog is empty right now.");
    }
}
