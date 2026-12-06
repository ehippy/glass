//! The icon names widgets may use: Bootstrap Icons (icons.getbootstrap.com, MIT), vendored at
//! vendor/bootstrap-icons/ and drawn by the page from that sprite. A widget carries only a name,
//! so a sender can't make the page load anything.

use std::collections::HashSet;
use std::sync::OnceLock;

const SPRITE: &str = include_str!("../../vendor/bootstrap-icons/bootstrap-icons.svg");

/// Whether `name` is an icon in the sprite ("thermometer-half", "cpu-fill").
pub fn known(name: &str) -> bool {
    static NAMES: OnceLock<HashSet<&'static str>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            SPRITE
                .split("<symbol ")
                .skip(1)
                .filter_map(|s| s.split('>').next()?.split(" id=\"").nth(1)?.split('"').next())
                .collect()
        })
        .contains(name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_come_from_the_sprite() {
        for name in ["thermometer-half", "cpu-fill", "music-note-beamed", "0-circle"] {
            assert!(super::known(name), "{name}");
        }
        for name in ["", "not-an-icon", "../x", "https://example.com/i.svg"] {
            assert!(!super::known(name), "{name}");
        }
    }
}
