//! Powers the physical screen down while she's off (`[screen]` in glassd.toml). The page already
//! goes black in "off", but an LCD still glows behind the mirror; this runs a command (on the Pi,
//! `wlopm --off '*'`: HDMI power saving) once the page has faded, and its pair when she wakes.

use std::time::Duration;

use tokio::sync::broadcast::error::RecvError;

use crate::config::Screen;
use crate::hub::{Frame, Hub};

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
            rx.recv().await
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
