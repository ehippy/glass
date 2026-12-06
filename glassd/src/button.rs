//! The push button under the mirror, on a GPIO line wired to ground (`[button]` in glassd.toml).
//! Watched with libgpiod's `gpiomon` (Raspberry Pi OS ships it) using the internal pull-up, so the
//! line reads high at rest and low while pressed. A press interrupts her at once if she's talking
//! (the same way talking over her does). A tap becomes `Control::Button`; a double click turns the
//! screen off or back on; held for `HOLD`, the Pi reboots.
//!
//! This is the sanity control for when she's misbehaving, so it leans on as little of her as it
//! can: it runs on its own thread and runtime, restarts if it panics, and neither the screen nor
//! the reboot waits on her voice loop, the network or the audio locks. Only edges count, so a line
//! stuck low can't reboot the Pi over and over.

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use crate::audio::Audio;
use crate::config::{Button, Screen};
use crate::hub::Hub;
use crate::voice::Control;

/// The contacts chatter for microseconds on press and release. A press only counts if the
/// line had been released at least this long, so release chatter never counts as a press.
const SETTLE: f64 = 0.03;
/// Held at least this long (seconds): no longer a tap, so letting go does nothing.
const LONG: f64 = 0.8;
/// A second tap within this long (seconds) of the first is a double click.
const DOUBLE: f64 = 0.3;
/// Held this long (seconds): reboot, without waiting for the release.
const HOLD: f64 = 5.0;
/// How long she gets to switch the screen herself before the panel is switched without her.
const SCREEN_ANSWER: Duration = Duration::from_secs(1);
/// How long the panel command and `systemctl reboot` get.
const COMMAND_LIMIT: Duration = Duration::from_secs(20);

/// Starts watching the button on a thread of its own, away from her runtime.
pub fn spawn(
    cfg: Button,
    screen: Screen,
    hub: Hub,
    ctl: mpsc::Sender<Control>,
    barge: Arc<watch::Sender<u64>>,
    audio: Arc<Audio>,
) {
    if cfg.line.is_none() {
        return;
    }
    let body = move || loop {
        let (cfg, screen, hub, ctl, barge, audio) =
            (cfg.clone(), screen.clone(), hub.clone(), ctl.clone(), barge.clone(), audio.clone());
        let attempt =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt.block_on(run(cfg, screen, hub, ctl, barge, audio)),
                    Err(e) => tracing::warn!("button: no runtime: {e}"),
                },
            ));
        if attempt.is_err() {
            tracing::warn!("button: watcher panicked; restarting it");
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    if let Err(e) = std::thread::Builder::new().name("button".into()).spawn(body) {
        tracing::warn!("button: can't start its thread: {e}");
    }
}

async fn run(
    cfg: Button,
    screen: Screen,
    hub: Hub,
    ctl: mpsc::Sender<Control>,
    barge: Arc<watch::Sender<u64>>,
    audio: Arc<Audio>,
) {
    let Some(line) = cfg.line else { return };
    let mut warned = false;
    let clock = Instant::now();
    let now = move || clock.elapsed().as_secs_f64();
    // the screen state she didn't get to confirm; hers again once she catches up
    let mut forced = None;
    loop {
        let child = Command::new("gpiomon")
            .args(["--bias=pull-up", "--chip", &cfg.chip, &line.to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                if !warned {
                    tracing::warn!("button: can't run gpiomon ({e}); install gpiod or remove [button] line");
                    warned = true;
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
        };
        tracing::info!("button: watching {} line {line}", cfg.chip);
        let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
        // (level is high, since when) in gpiomon's timestamps (seconds)
        let mut edges = Edges::default();
        let mut gesture = Gesture::default();
        loop {
            if let Some(action) = gesture.tick(now()) {
                act(action, &screen, &hub, &ctl, &barge, &audio, &mut forced).await;
                if action == Action::Reboot {
                    gesture = Gesture::default(); // still here: it didn't take, so she can be held again
                }
            }
            // a release only counts once the line has stayed up: wait out the chatter
            let wait =
                if edges.releasing() { Some(SETTLE) } else { gesture.deadline().map(|at| (at - now()).max(0.0)) };
            let next = match wait {
                Some(wait) => match tokio::time::timeout(Duration::from_secs_f64(wait), lines.next_line()).await {
                    Ok(n) => n,
                    Err(_) => {
                        if edges.releasing() {
                            let action = edges.settle().and_then(|p| gesture.press(p, now()));
                            if let Some(action) = action {
                                act(action, &screen, &hub, &ctl, &barge, &audio, &mut forced).await;
                            }
                        }
                        continue;
                    }
                },
                None => lines.next_line().await,
            };
            let Ok(Some(event)) = next else { break };
            let mut parts = event.split_whitespace();
            let (Some(Ok(at)), Some(edge)) = (parts.next().map(str::parse::<f64>), parts.next()) else { continue };
            for press in edges.edge(at, edge == "rising") {
                if let Some(action) = gesture.press(press, now()) {
                    act(action, &screen, &hub, &ctl, &barge, &audio, &mut forced).await;
                }
            }
        }
        let err = match child.stderr.take() {
            Some(e) => {
                let mut s = String::new();
                let _ = tokio::io::AsyncReadExt::read_to_string(&mut BufReader::new(e), &mut s).await;
                s
            }
            None => String::new(),
        };
        tracing::warn!("button: gpiomon exited ({}); retrying", err.trim());
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn act(
    action: Action,
    screen: &Screen,
    hub: &Hub,
    ctl: &mpsc::Sender<Control>,
    barge: &watch::Sender<u64>,
    audio: &Arc<Audio>,
    forced: &mut Option<bool>,
) {
    match action {
        Action::Interrupt => {
            if audio.replying.load(Ordering::Relaxed) {
                barge.send_modify(|n| *n += 1);
            }
        }
        Action::Tap => {
            tracing::info!("button: tap");
            let _ = ctl.try_send(Control::Button);
        }
        Action::Double => toggle_screen(screen, hub, ctl, audio, forced).await,
        Action::Reboot => reboot(audio).await,
    }
}

/// Audio calls take its locks, so they get a thread they can get stuck on instead of this one.
fn with_audio(audio: &Arc<Audio>, f: impl FnOnce(&Audio) + Send + 'static) {
    let audio = audio.clone();
    std::thread::spawn(move || f(&audio));
}

/// Normally she does this herself. If she doesn't answer (she's stuck, or busy), the panel is
/// switched without her; she catches up from the queued request if she can.
async fn toggle_screen(
    screen: &Screen,
    hub: &Hub,
    ctl: &mpsc::Sender<Control>,
    audio: &Arc<Audio>,
    forced: &mut Option<bool>,
) {
    let off = !forced.unwrap_or_else(|| hub.is_off());
    tracing::info!("button: double click, screen {}", if off { "off" } else { "on" });
    if off {
        with_audio(audio, Audio::stop_speech);
    }
    let _ = ctl.try_send(Control::Screen(off));
    let deadline = Instant::now() + SCREEN_ANSWER;
    while Instant::now() < deadline {
        if hub.is_off() == off {
            *forced = None;
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tracing::warn!("button: she didn't switch the screen; switching the panel directly");
    let command = if off { &screen.off_command } else { &screen.on_command };
    if !command.trim().is_empty() {
        run_limited(Command::new("sh").args(["-c", command])).await;
    }
    *forced = Some(off);
}

/// A chime so whoever's holding it knows it took, then the reboot, whatever state she's in.
async fn reboot(audio: &Arc<Audio>) {
    tracing::warn!("button: held {HOLD} s, rebooting");
    with_audio(audio, |a| {
        let (samples, rate) = Audio::chime();
        a.play_alert(&samples, rate);
    });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    if !run_limited(Command::new("systemctl").arg("reboot")).await {
        run_limited(Command::new("systemctl").args(["reboot", "--force"])).await;
    }
    // a successful reboot takes this process with it; give it time before re-arming the button
    tokio::time::sleep(COMMAND_LIMIT).await;
}

async fn run_limited(command: &mut Command) -> bool {
    let shown = format!("{:?}", command.as_std());
    match tokio::time::timeout(COMMAND_LIMIT, command.kill_on_drop(true).status()).await {
        Ok(Ok(s)) if s.success() => true,
        Ok(Ok(s)) => {
            tracing::warn!("button: {shown} exited with {s}");
            false
        }
        Ok(Err(e)) => {
            tracing::warn!("button: can't run {shown}: {e}");
            false
        }
        Err(_) => {
            tracing::warn!("button: {shown} timed out");
            false
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Action {
    /// A press went down: cut her off if she's talking.
    Interrupt,
    Tap,
    Double,
    Reboot,
}

/// Turns presses into what they mean. Times are seconds on one clock.
#[derive(Default)]
struct Gesture {
    /// A press is down, and reboots at this time if it stays down.
    hold_until: Option<f64>,
    /// A tap happened; it's a plain tap unless another comes by this time.
    tap_until: Option<f64>,
}

impl Gesture {
    fn press(&mut self, press: Press, now: f64) -> Option<Action> {
        match press {
            Press::Down => {
                self.hold_until = Some(now + HOLD);
                Some(Action::Interrupt)
            }
            Press::Short => {
                self.hold_until = None;
                match self.tap_until.take() {
                    Some(_) => Some(Action::Double),
                    None => {
                        self.tap_until = Some(now + DOUBLE);
                        None
                    }
                }
            }
            Press::Long => {
                self.hold_until = None;
                None
            }
        }
    }

    /// The next time `tick` has something to do.
    fn deadline(&self) -> Option<f64> {
        match (self.hold_until, self.tap_until) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn tick(&mut self, now: f64) -> Option<Action> {
        if self.hold_until.is_some_and(|at| now >= at) {
            self.hold_until = None;
            self.tap_until = None;
            return Some(Action::Reboot);
        }
        // a second press is under way: wait for how it ends
        if self.hold_until.is_none() && self.tap_until.is_some_and(|at| now >= at) {
            self.tap_until = None;
            return Some(Action::Tap);
        }
        None
    }
}

#[derive(Debug, PartialEq)]
enum Press {
    /// A press went down (counted once, however the contacts chatter).
    Down,
    /// ...and came back up for good, quickly...
    Short,
    /// ...or after `LONG`.
    Long,
}

/// Debounces gpiomon's edges (times in seconds): the line is high at rest, low while pressed.
/// Contacts chatter for microseconds both ways, so a press counts once the line had been up
/// for `SETTLE`, and a release once it stays up that long (`settle`, from a timer).
struct Edges {
    high: bool,
    high_since: f64,
    pressed_at: Option<f64>,
    released_at: Option<f64>,
}

impl Default for Edges {
    fn default() -> Self {
        Self { high: true, high_since: f64::NEG_INFINITY, pressed_at: None, released_at: None }
    }
}

impl Edges {
    fn releasing(&self) -> bool {
        self.released_at.is_some()
    }

    /// The line stayed up: the press is over.
    fn settle(&mut self) -> Option<Press> {
        let up = self.released_at.take()?;
        let down = self.pressed_at.take()?;
        Some(if up - down >= LONG { Press::Long } else { Press::Short })
    }

    fn edge(&mut self, at: f64, rising: bool) -> Vec<Press> {
        let mut out = Vec::new();
        if rising && !self.high {
            (self.high, self.high_since) = (true, at);
            if self.pressed_at.is_some() {
                self.released_at = Some(at);
            }
        } else if !rising && self.high {
            self.high = false;
            match self.released_at {
                // down again right after coming up: that was chatter, still the same press
                Some(up) if at - up < SETTLE => self.released_at = None,
                _ => {
                    out.extend(self.settle());
                    if at - self.high_since >= SETTLE {
                        self.pressed_at = Some(at);
                        out.push(Press::Down);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(events: &[(f64, bool)]) -> Vec<Press> {
        let mut e = Edges::default();
        let mut out: Vec<Press> = events.iter().flat_map(|&(at, rising)| e.edge(at, rising)).collect();
        out.extend(e.settle()); // the timer firing after the last edge
        out
    }

    #[test]
    fn short_long_and_chatter() {
        // a tap, with microsecond chatter on press and release
        assert_eq!(
            run(&[
                (10.0, false),
                (10.00001, true),
                (10.00002, false),
                (10.15, true),
                (10.15001, false),
                (10.15002, true)
            ]),
            [Press::Down, Press::Short]
        );
        // held for a second, chattering as it closes
        assert_eq!(
            run(&[(10.0, false), (10.00001, true), (10.00002, false), (11.0, true)]),
            [Press::Down, Press::Long]
        );
        // two taps in a row are two presses
        assert_eq!(
            run(&[(10.0, false), (10.1, true), (10.5, false), (10.6, true)]),
            [Press::Down, Press::Short, Press::Down, Press::Short]
        );
    }

    #[test]
    fn a_tap_waits_to_see_if_its_a_double_click() {
        let mut g = Gesture::default();
        assert_eq!(g.press(Press::Down, 0.0), Some(Action::Interrupt));
        assert_eq!(g.press(Press::Short, 0.1), None);
        assert_eq!(g.tick(0.2), None);
        assert_eq!(g.deadline(), Some(0.1 + DOUBLE));
        assert_eq!(g.tick(0.1 + DOUBLE), Some(Action::Tap));
        assert_eq!(g.deadline(), None);
    }

    #[test]
    fn two_quick_taps_are_a_double_click_and_no_tap() {
        let mut g = Gesture::default();
        g.press(Press::Down, 0.0);
        g.press(Press::Short, 0.1);
        g.press(Press::Down, 0.25);
        // the second press outlasts the window, and it's still not a tap
        assert_eq!(g.tick(0.5), None);
        assert_eq!(g.press(Press::Short, 0.55), Some(Action::Double));
        assert_eq!(g.tick(10.0), None);
    }

    #[test]
    fn holding_reboots_without_waiting_for_the_release() {
        let mut g = Gesture::default();
        g.press(Press::Down, 0.0);
        assert_eq!(g.tick(HOLD - 0.01), None);
        assert_eq!(g.tick(HOLD), Some(Action::Reboot));
        assert_eq!(g.tick(HOLD + 1.0), None);
    }

    #[test]
    fn letting_go_early_cancels_the_reboot() {
        let mut g = Gesture::default();
        g.press(Press::Down, 0.0);
        assert_eq!(g.press(Press::Long, 2.0), None);
        assert_eq!(g.tick(10.0), None);
        assert_eq!(g.deadline(), None);
    }

    #[test]
    fn nothing_held_at_the_start_means_no_reboot() {
        // a line already stuck low gives gpiomon no edge, so no press ever starts
        let mut g = Gesture::default();
        assert_eq!(g.tick(1000.0), None);
    }
}
