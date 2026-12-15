//! Powers the physical screen down while she's off (`[screen]` in glassd.toml). The page already
//! goes black in "off", but an LCD still glows behind the mirror; this runs a command (on the Pi,
//! `wlopm --off '*'`: HDMI power saving) once the page has faded, and its pair when she wakes.

use std::time::Duration;

use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;

use crate::config::Screen;
use crate::hub::{Frame, Hub};

static LIT: Notify = Notify::const_new();

/// Something may have just powered the panel up behind our back; if she's off, it goes down again.
pub fn lit() {
    LIT.notify_one();
}

pub async fn run(cfg: Screen, hub: Hub) {
    if cfg.off_command.trim().is_empty() {
        return;
    }
    let mut rx = hub.subscribe();
    // A quiet-hours boot can start off. Otherwise wake a panel left asleep by a restart.
    let mut off = hub.is_off();
    shell(if off { &cfg.off_command } else { &cfg.on_command }).await;
    let mut powered_down = off;
    let delay = Duration::from_secs_f32(cfg.off_delay_seconds.max(0.0));
    let mut power_down_at = tokio::time::Instant::now();
    loop {
        // while off and not yet powered down, wait out the fade (a wake in the meantime cancels it);
        // a fixed deadline, since audio frames keep arriving the whole time
        let frame = if off && !powered_down {
            tokio::select! {
                f = rx.recv() => f,
                _ = tokio::time::sleep_until(power_down_at) => {
                    tracing::info!("screen: powering down");
                    shell(&cfg.off_command).await;
                    powered_down = true;
                    continue;
                }
            }
        } else {
            tokio::select! {
                f = rx.recv() => f,
                _ = LIT.notified() => {
                    if powered_down {
                        shell(&cfg.off_command).await;
                    }
                    continue;
                }
            }
        };
        let text = match frame {
            Ok(Frame::Text(t)) => t,
            Ok(Frame::Binary(_)) | Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        if !text.contains(r#""t":"state""#) {
            continue;
        }
        let now_off = text.contains(r#""state":"off""#);
        if now_off == off {
            continue;
        }
        off = now_off;
        if off {
            power_down_at = tokio::time::Instant::now() + delay;
        } else if powered_down {
            tracing::info!("screen: powering up");
            shell(&cfg.on_command).await;
            powered_down = false;
        }
    }
}

async fn shell(command: &str) {
    if command.trim().is_empty() {
        return;
    }
    match tokio::process::Command::new("sh").args(["-c", command]).status().await {
        Ok(s) if s.success() => {}
        Ok(s) => tracing::warn!("screen: `{command}` exited with {s}"),
        Err(e) => tracing::warn!("screen: can't run `{command}`: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_panel_lit_behind_her_back_goes_dark_again_only_while_shes_off() {
        let file = std::env::temp_dir().join(format!("glass-screen-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let cfg = Screen {
            off_command: format!("echo off >> {}", file.display()),
            on_command: format!("echo on >> {}", file.display()),
            off_delay_seconds: 0.0,
            ..Screen::default()
        };
        let said = async |want: &str| {
            for _ in 0..200 {
                if std::fs::read_to_string(&file).unwrap_or_default() == want {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // and nothing more comes after it
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), want);
        };
        let hub = Hub::new();
        hub.state("off");
        let task = tokio::spawn(run(cfg, hub.clone()));
        said("off\n").await;
        lit();
        said("off\noff\n").await;
        hub.state("ambient");
        said("off\noff\non\n").await;
        lit();
        said("off\noff\non\n").await;
        task.abort();
        let _ = std::fs::remove_file(file);
    }
}
