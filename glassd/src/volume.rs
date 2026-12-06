//! The mirror's speaker volume (`[volume]` in glassd.toml): her voice and any video both come out
//! of it. Under it, each has its own level: her voice here (`voice_*`, scaled in software) and the
//! video's in video.rs. Sets the speaker's own hardware level with a command (on the Pi, `amixer` on the
//! reSpeaker): day and night levels on a schedule, re-applied now and then in case the speaker was
//! unplugged. A level asked for by voice ("turn it up", "set the volume to 70") holds until the
//! next day/night switch, then the schedule takes over again.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::config::Volume;

/// "Turn it up" / "quieter", in the command's percent.
const STEP: u32 = 8;

static SPEAKER: OnceLock<Speaker> = OnceLock::new();

struct Speaker {
    cfg: Volume,
    quiet_hours: crate::settings::QuietHours,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What was last applied.
    level: Option<u32>,
    /// Asked for by voice, and whether it was night then: held until that changes.
    held: Option<(u32, bool)>,
}

impl Speaker {
    fn night(&self) -> bool {
        if self.cfg.night_hours.trim().is_empty() {
            self.quiet_hours.active()
        } else {
            crate::notify::in_quiet_hours(&self.cfg.night_hours, &crate::clock::local("%H:%M"))
        }
    }

    /// The level to be at now: a held one while the day/night it was set in lasts, else the schedule.
    fn wanted(&self) -> u32 {
        let night = self.night();
        let mut st = self.state.lock().unwrap();
        if st.held.is_some_and(|(_, n)| n != night) {
            tracing::info!("volume: back to the {} level", if night { "night" } else { "day" });
            st.held = None;
        }
        st.held.map(|(l, _)| l).unwrap_or(if night { self.cfg.night } else { self.cfg.day })
    }

    async fn apply(&self, level: u32) -> Result<(), String> {
        let command = self.cfg.command.replace("{}", &level.to_string());
        let result = match tokio::process::Command::new("sh").args(["-c", &command]).status().await {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("`{command}` exited with {s}")),
            Err(e) => Err(format!("can't run `{command}`: {e}")),
        };
        if result.is_ok() {
            self.state.lock().unwrap().level = Some(level);
        }
        result
    }
}

pub async fn run(cfg: Volume, quiet_hours: crate::settings::QuietHours) {
    if cfg.command.trim().is_empty() {
        return;
    }
    let _ = SPEAKER.set(Speaker { cfg, quiet_hours, state: Default::default() });
    let speaker = SPEAKER.get().unwrap();
    let mut since_applied = 0u32;
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    loop {
        tick.tick().await;
        let level = speaker.wanted();
        let last = speaker.state.lock().unwrap().level;
        since_applied += 1;
        // every 10 minutes regardless: a replugged speaker comes back at its own default
        if last == Some(level) && since_applied < 20 {
            continue;
        }
        if last != Some(level) {
            tracing::info!("volume: {level}%");
            // the schedule switching day/night (not the first setting at startup)
            if last.is_some() {
                crate::pop::level(if speaker.night() { "Night volume" } else { "Day volume" }, level as f64);
            }
        }
        if let Err(e) = speaker.apply(level).await {
            tracing::warn!("volume: {e}");
        }
        since_applied = 0;
    }
}

/// Her voice's own step, in its 0-100 level (0.6 dB each, so 10 is 6 dB).
const VOICE_STEP: u32 = 10;
/// The quietest her voice goes by voice. At 0 she's mute with nothing on screen to say so, and
/// "stop talking" once got her there (2026-12-03); ending a reply is the rule's job, not volume's.
const VOICE_FLOOR: u32 = 10;

/// The voice tool: `now`, `up`, `down`, or `set` with a level 0-100 for the speaker (her voice and
/// any video); `voice_up`, `voice_down`, `voice_set` for her voice alone, under the speaker's level.
pub async fn act(action: &str, level: Option<f64>) -> String {
    let asked = || level.filter(|l| l.is_finite()).map(|l| l.clamp(0.0, 100.0).round() as u32);
    if let Some(which) = action.strip_prefix("voice_") {
        let voice = &crate::audio::VOICE_LEVEL;
        let current = voice.load(Ordering::Relaxed);
        let next = match which {
            "up" if current >= 100 => {
                return "My voice is already as loud as the speaker; turning the speaker up raises the video too."
                    .into();
            }
            "up" => (current + VOICE_STEP).min(100),
            "down" if current <= VOICE_FLOOR => {
                return format!(
                    "My voice is already as quiet as it goes ({VOICE_FLOOR}); turn the speaker down for quieter."
                );
            }
            "down" => current.saturating_sub(VOICE_STEP).max(VOICE_FLOOR),
            "set" => match asked() {
                Some(l) => l.max(VOICE_FLOOR),
                None => return "error: voice_set needs a level from 0 to 100".into(),
            },
            _ => return "error: action must be now, up, down, set, voice_up, voice_down or voice_set".into(),
        };
        voice.store(next, Ordering::Relaxed);
        tracing::info!("volume: voice {next}");
        crate::pop::level("Her voice", next as f64);
        return format!("My voice is at {next}.");
    }
    let Some(speaker) = SPEAKER.get() else {
        return "error: the mirror's volume isn't set up ([volume] command is empty)".into();
    };
    let current = speaker.state.lock().unwrap().level.unwrap_or_else(|| speaker.wanted());
    let next = match action {
        "now" => {
            let held = speaker.state.lock().unwrap().held.is_some();
            let voice = crate::audio::VOICE_LEVEL.load(Ordering::Relaxed);
            return format!(
                "The mirror's volume is at {current}{}; my voice is at {voice}{}.",
                if held {
                    ""
                } else if speaker.night() {
                    ", its night level"
                } else {
                    ", its day level"
                },
                if voice >= 100 { " (full)" } else { "" }
            );
        }
        "up" => (current + STEP).min(100),
        "down" => current.saturating_sub(STEP),
        "set" => match asked() {
            Some(l) => l,
            None => return "error: set needs a level from 0 to 100".into(),
        },
        _ => return "error: action must be now, up, down, set, voice_up, voice_down or voice_set".into(),
    };
    let night = speaker.night();
    speaker.state.lock().unwrap().held = Some((next, night));
    match speaker.apply(next).await {
        Ok(()) => {
            crate::pop::level("Volume", next as f64);
            format!("The mirror's volume is at {next}.")
        }
        Err(e) => format!("error: {e}"),
    }
}
