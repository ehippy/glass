//! The live household override for the quiet-hours window.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub struct QuietHours {
    window: Arc<Mutex<String>>,
    file: Option<PathBuf>,
}

fn valid(value: &str) -> bool {
    fn time(value: &str) -> bool {
        let b = value.as_bytes();
        if b.len() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
            return false;
        }
        let hour = 10 * (b[0] - b'0') + b[1] - b'0';
        let minute = 10 * (b[3] - b'0') + b[4] - b'0';
        hour < 24 && minute < 60
    }
    value.is_empty() || value.split_once('-').is_some_and(|(a, b)| time(a) && time(b) && a != b)
}

impl QuietHours {
    pub fn load(file: PathBuf, default: String) -> Self {
        let window = match std::fs::read_to_string(&file) {
            Ok(window) if valid(window.trim()) => window.trim().into(),
            Ok(_) => {
                tracing::warn!("ignoring invalid quiet-hours override in {}", file.display());
                default
            }
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("reading quiet-hours override {}: {error}", file.display());
                }
                default
            }
        };
        Self { file: Some(file), window: Arc::new(Mutex::new(window)) }
    }

    pub fn get(&self) -> String {
        self.window.lock().unwrap().clone()
    }

    pub fn active(&self) -> bool {
        let window = self.window.lock().unwrap();
        !window.is_empty() && crate::notify::in_quiet_hours(&window, &crate::clock::local("%H:%M"))
    }

    pub fn set(&self, window: &str) -> Result<(), String> {
        let window = window.trim();
        if !valid(window) {
            return Err("Enter a local window like 22:30-07:00, or leave it blank to disable.".into());
        }
        let file = self.file.as_ref().ok_or("Quiet-hours settings are unavailable.")?;
        let mut current = self.window.lock().unwrap();
        let temp = file.with_extension("tmp");
        std::fs::write(&temp, window).and_then(|_| std::fs::rename(temp, file)).map_err(|e| e.to_string())?;
        *current = window.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_midnight_wrap_and_persists_only_valid_time_ranges() {
        let file = std::env::temp_dir().join(format!("glass-quiet-{}.txt", std::process::id()));
        let hours = QuietHours::load(file.clone(), "22:30-07:00".into());
        assert!(hours.set("25:00-07:00").is_err());
        assert_eq!(hours.get(), "22:30-07:00");
        hours.set("23:00-06:30").unwrap();
        assert_eq!(QuietHours::load(file.clone(), String::new()).get(), "23:00-06:30");
        hours.set("").unwrap();
        assert_eq!(QuietHours::load(file.clone(), "22:30-07:00".into()).get(), "");
        let _ = std::fs::remove_file(file);
    }
}
