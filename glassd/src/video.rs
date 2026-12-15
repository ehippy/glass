//! Video on the mirror: a show from the home library (listed over ssh, streamed over sftp from
//! the NAS) or a YouTube video. Two players, one set of controls:
//!
//! - The page: when the browser can decode the file (H.264, VP9, AV1, 8-bit), glassd repackages it
//!   with ffmpeg (video copied, audio to AAC, fragmented MP4) at /video/media and the page plays it
//!   in a <video> drawn inside the swarm (the "video" scene). The page reports where it is over
//!   the WebSocket; seeking restarts the stream at the new time.
//! - mpv, full screen over the kiosk page, for everything else (HEVC, 10-bit, YouTube) and when the
//!   page can't play a file after all. glassd drives it through mpv's JSON IPC socket; when the
//!   video ends mpv exits and the page is back.
//!
//! Library shows pick up where they left off: the episode playing is saved per show (every 30 s
//! and on stop) and mpv's watch-later files hold the position inside it. While she listens,
//! thinks or speaks the video ducks; "off" (goodnight) stops it.
//!
//! One `Video` for the whole process, behind `init`/`get`, so the voice tools and the command
//! API reach the same mpv without threading it through every constructor.

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::broadcast::error::RecvError;

use crate::config;
use crate::hub::{Frame, Hub};

const VIDEO_EXT: [&str; 7] = ["mkv", "mp4", "m4v", "avi", "webm", "mov", "ts"];
/// The library listing is one `find` over ssh; shows don't appear often.
const INDEX_TTL: Duration = Duration::from_secs(600);
/// "Turn it up" / "quieter" on a video, in mpv's 0-100.
const VOLUME_STEP: f64 = 10.0;
const ACTIONS: &str = "error: action must be play, random, pause, resume, stop, next, previous, seek, volume, volume_up, volume_down, mute, unmute, full_screen, subtitles, audio, tracks or now";

static VIDEO: OnceLock<Video> = OnceLock::new();
/// Videos started or resumed since glassd began: a turn that changes it put a video on.
static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// See STARTED: her conversation ends with the turn that puts a video on, so it plays at its level.
pub fn started() -> u64 {
    STARTED.load(std::sync::atomic::Ordering::Relaxed)
}
/// The page's video, in `watch_later_dir`: see `Kept`.
const KEPT_FILE: &str = "page-now.json";

/// Sets up video when `[video] enabled`; afterwards `get` finds it.
pub fn init(cfg: &config::Video, hub: Hub) {
    if !cfg.enabled {
        return;
    }
    // a glassd that went while mpv was up left the panel as mpv wanted it
    if !cfg.mpv_after.trim().is_empty() {
        let after = cfg.mpv_after.clone();
        tokio::spawn(async move { restore_panel(&after).await });
    }
    if VIDEO.set(Video::new(cfg.clone(), hub.clone())).is_ok() {
        tokio::spawn(follow(hub));
    }
}

/// Which mpv is the latest, so an older one's exit doesn't undo a newer one's `mpv_before`.
/// Bumped when a launch takes the panel, so it doubles as that mpv's claim on it.
static MPV_GEN: AtomicU64 = AtomicU64::new(0);

/// What's covering full screen: the only things that turn the panel are these, and a turn must
/// outlive its cover only until the last cover standing ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cover {
    Web,
    Mpv,
    /// A sender's picture, turned for it by cast.rs for as long as the session lasts.
    Cast,
}

/// Who holds the panel's turn: the cover that claimed it last, and the id of that claim.
static PANEL: tokio::sync::Mutex<Option<(Cover, u64)>> = tokio::sync::Mutex::const_new(None);
/// Bumped per claim, so ids are unique and each cover keeps its own in its own bookkeeping.
static PANEL_CLAIM: AtomicU64 = AtomicU64::new(0);

/// What a release does: restore the panel, pass the turn to the other cover still standing, or
/// do nothing because someone else took the turn over.
#[derive(Debug, PartialEq, Eq)]
enum HandBack {
    Restore,
    Pass((Cover, u64)),
    Nothing,
}

/// The whole ownership rule, out of the async code so it can be tested: whoever holds the turn
/// restores it when no other cover is up, or hands it to the one that is; a cover that no longer
/// holds the turn does nothing, because whoever took it over restores when it ends.
fn hand_back(owner: Option<(Cover, u64)>, me: (Cover, u64), other: Option<(Cover, u64)>) -> HandBack {
    if owner != Some(me) {
        return HandBack::Nothing;
    }
    match other {
        Some(next) => HandBack::Pass(next),
        None => HandBack::Restore,
    }
}

/// Turn the panel for a cover coming up, and take the turn. The turn command runs even if the
/// other kind of cover is already up (it's idempotent): if that cover is in fact on its way out,
/// its restore — serialized on this same lock — will have finished before this turn lands.
pub async fn claim_panel(who: Cover, before: &str) -> u64 {
    let mut turn = PANEL.lock().await;
    run_shell(before).await;
    let id = PANEL_CLAIM.fetch_add(1, Ordering::SeqCst) + 1;
    *turn = Some((who, id));
    id
}

/// A cover we own the turn for has ended (or failed to come up): act per [`hand_back`], all of it
/// under the panel lock so a restore in progress can never finish after a newer claim's turn.
/// `other` is the other kind of cover's live claim, if it's up.
pub async fn release_panel(me: (Cover, u64), other: Option<(Cover, u64)>, after: &str) {
    let mut turn = PANEL.lock().await;
    match hand_back(*turn, me, other) {
        HandBack::Restore => {
            *turn = None;
            restore_panel(after).await;
        }
        HandBack::Pass(next) => *turn = Some(next),
        HandBack::Nothing => {}
    }
}

/// mpv's live claim on the panel, for the web side to hand its turn to.
pub fn mpv_claim() -> Option<u64> {
    mpv_up().then(|| MPV_GEN.load(Ordering::SeqCst))
}

/// Whoever else is covering the screen and holds the panel's turn, so a cover coming down can hand
/// the turn on rather than restore a panel the next cover still needs turned. A cast asks, and gets
/// the web window in preference to mpv because that one comes and goes on its own.
pub fn standing_cover() -> Option<(Cover, u64)> {
    crate::web::cover().map(|id| (Cover::Web, id)).or_else(|| mpv_claim().map(|id| (Cover::Mpv, id)))
}

/// Turn the panel back for the page. `wlr-randr` powers an output up whatever it was told to change,
/// so a glass that was asleep has to be put back to sleep.
pub(crate) async fn restore_panel(after: &str) {
    if after.trim().is_empty() {
        return;
    }
    run_shell(after).await;
    crate::screen::lit();
}

async fn run_shell(command: &str) {
    if command.trim().is_empty() {
        return;
    }
    match tokio::time::timeout(Duration::from_secs(5), Command::new("sh").args(["-c", command]).status()).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(Ok(status)) => tracing::warn!("video: `{command}` exited {status}"),
        Ok(Err(e)) => tracing::warn!("video: can't run `{command}`: {e}"),
        Err(_) => tracing::warn!("video: `{command}` took too long"),
    }
}

pub fn get() -> Option<&'static Video> {
    VIDEO.get()
}

static WIDGETS: OnceLock<crate::widgets::Widgets> = OnceLock::new();

/// The widget preferences, for where the household put the video (`local/video`).
pub fn set_widgets(widgets: crate::widgets::Widgets) {
    let _ = WIDGETS.set(widgets);
}

/// The household put the video somewhere (a corner, the shelf, a size): it plays there, not full screen.
fn placed() -> bool {
    WIDGETS
        .get()
        .and_then(|w| w.preferences().get(WIDGET).cloned())
        .is_some_and(|p| !p.hidden && (p.pinned || p.slot.is_some() || p.size.is_some()))
}

/// A video is on the mirror (the page's, or mpv still running), for voice.rs: while one plays its
/// sound reaches the mic, so she needs her name for every request and only her name interrupts her.
pub fn active() -> bool {
    get().is_some_and(|v| {
        let mut st = v.state.lock().unwrap();
        st.page.is_some() || st.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    })
}

/// A video is playing in the page (not mpv), so it has a widget to place.
pub fn in_page() -> bool {
    get().is_some_and(|v| v.state.lock().unwrap().page.is_some())
}

/// mpv itself is up (not a video inside the page): it, and only it besides a web window, holds the
/// panel turned for full screen, so the web window must not hand the panel back while it plays.
pub fn mpv_up() -> bool {
    get().is_some_and(|v| v.state.lock().unwrap().child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))))
}

/// The page's video as a widget: placed and sized like any other.
pub const WIDGET: &str = "local/video";

/// The voice tool and the API: `None` when video is turned off.
pub async fn act(args: &Value) -> String {
    match get() {
        Some(v) => v.act(args).await,
        None => "error: video isn't set up on this mirror ([video] enabled = false)".into(),
    }
}

/// The page's report on its <video> (from the WebSocket).
pub fn page_report(m: &Value) {
    if let Some(v) = get() {
        v.on_page_report(m);
    }
}

/// The page's stream, for GET /video/media?g=N.
pub fn media(g: u64) -> Option<impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static> {
    get()?.media(g)
}

/// The page's subtitles, for GET /video/subs?g=N&s=M.
pub fn subs(
    g: u64,
    s: usize,
) -> Option<impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static> {
    get()?.subs(g, s)
}

/// The page's tracks, and which are on.
fn page_tracks(p: &Page) -> Tracks {
    Tracks {
        on_audio: p.audios.iter().position(|t| t.n == p.audio),
        on_sub: p.sub.and_then(|n| p.subs.iter().position(|t| t.n == n)),
        audio: p.audios.clone(),
        subs: p.subs.clone(),
    }
}

/// Whether the page can play a file, from ffprobe's JSON: H.264 (not 10-bit or 4:2:2), VP9 or AV1,
/// in 8-bit 4:2:0. The audio is re-encoded anyway; English or the default track is chosen.
fn judge(v: &Value) -> Probe {
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let dur = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    let audio: Vec<&Value> = streams.iter().filter(|s| s["codec_type"] == "audio").collect();
    let pick = audio
        .iter()
        .position(|s| s["tags"]["language"].as_str().is_some_and(|l| l.starts_with("en")))
        .or_else(|| audio.iter().position(|s| s["disposition"]["default"] == 1))
        .unwrap_or(0);
    let subs: Vec<Track> =
        streams.iter().filter(|s| s["codec_type"] == "subtitle").enumerate().map(|(n, s)| probe_track(s, n)).collect();
    let audios = audio.iter().enumerate().map(|(n, s)| probe_track(s, n)).collect();
    let mut probe = Probe { not_page: None, audio: pick, dur, aspect: 16.0 / 9.0, audios, subs };
    let Some(video) =
        streams.iter().find(|s| s["codec_type"] == "video" && s["codec_name"] != "mjpeg" && s["codec_name"] != "png")
    else {
        probe.not_page = Some("no video stream".into());
        return probe;
    };
    if let (Some(w), Some(h)) = (video["width"].as_f64(), video["height"].as_f64())
        && w > 0.0
        && h > 0.0
    {
        probe.aspect = w / h;
    }
    let codec = video["codec_name"].as_str().unwrap_or("?");
    let pix = video["pix_fmt"].as_str().unwrap_or("?");
    let profile = video["profile"].as_str().unwrap_or("");
    if !["h264", "vp9", "av1"].contains(&codec) {
        probe.not_page = Some(format!("{codec} video"));
    } else if !matches!(pix, "yuv420p" | "yuvj420p") {
        probe.not_page = Some(format!("{codec} in {pix}"));
    } else if codec == "h264" && (profile.contains("10") || profile.contains("4:2:2") || profile.contains("4:4:4")) {
        probe.not_page = Some(format!("h264 {profile}"));
    } else if dur <= 0.0 {
        probe.not_page = Some("no duration".into());
    }
    probe
}

pub struct Video {
    cfg: config::Video,
    hub: Hub,
    index: tokio::sync::Mutex<Option<(Instant, Vec<String>)>>,
    state: Mutex<State>,
    /// What the page was playing when glassd last stopped (from `kept_file`), until it's picked
    /// back up or something else plays.
    kept: Mutex<Option<Kept>>,
}

/// The page's video, saved with every new stream so a restart can pick it back up: the page keeps
/// its <video> (and reports it) while glassd, which feeds it, starts over.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Kept {
    page: Page,
    show: Option<String>,
}

#[derive(Default)]
struct State {
    child: Option<Child>,
    /// The library show playing, for saving progress; None for YouTube and links.
    show: Option<String>,
    /// mpv's (or the page's) volume before ducking, while ducked.
    ducked_from: Option<f64>,
    /// The video's level before "mute the video", for "unmute"; None when not muted.
    muted_from: Option<f64>,
    /// Set while the page is the player.
    page: Option<Page>,
    /// The page's stream counter: each new stream (file, seek) gets the next one.
    stream: u64,
    /// Her last voice state, to tell a wake ("listen" from rest) from her follow-up window
    /// ("listen" after answering).
    voice: String,
}

/// A video playing in the page's <video>, not in mpv.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Page {
    /// The playlist (sftp URLs, as mpv would take them) and the one playing.
    items: Vec<String>,
    index: usize,
    /// Where the stream playing starts in the file, seconds; the page reports time from there.
    offset: f64,
    /// Last known position in the file, and the file's length (from the probe).
    pos: f64,
    dur: f64,
    paused: bool,
    volume: f64,
    stream: u64,
    /// Which audio stream to send (ffmpeg's 0:a:N).
    audio: usize,
    /// The page has reported this stream playing.
    started: bool,
    /// The file's audio and subtitle tracks, and the subtitles shown (ffmpeg's 0:s:N), if any.
    #[serde(default)]
    audios: Vec<Track>,
    #[serde(default)]
    subs: Vec<Track>,
    #[serde(default)]
    sub: Option<usize>,
}

/// What ffprobe says about a file, for choosing the player.
#[derive(Debug, Default, PartialEq)]
struct Probe {
    /// Why the page can't play it; None = it can.
    not_page: Option<String>,
    audio: usize,
    dur: f64,
    aspect: f64,
    audios: Vec<Track>,
    subs: Vec<Track>,
}

/// What a request for the library resolved to.
#[derive(Debug, PartialEq)]
struct Pick {
    show: String,
    /// Every episode of the show, in order, as paths in the listing.
    files: Vec<String>,
    start: usize,
}

/// Track choices carried from one episode to the next, so a show stays in the language picked.
#[derive(Clone, Debug, Default)]
struct Prefs {
    /// The audio language's tag.
    audio: Option<String>,
    /// Subtitles off (Some(None)) or in a language (its tag); None: the file's own defaults.
    sub: Option<Option<String>>,
}

impl Prefs {
    fn of(p: &Page) -> Self {
        let lang = |ts: &[Track], n: usize| ts.iter().find(|t| t.n == n).and_then(|t| t.lang.clone());
        Prefs {
            audio: lang(&p.audios, p.audio),
            sub: (!p.subs.is_empty()).then(|| p.sub.and_then(|n| lang(&p.subs, n))),
        }
    }

    /// The audio stream and subtitles (ffmpeg's numbers) to play a probed file with. With no
    /// choice carried over, subtitles come on by themselves when the audio isn't English.
    fn apply(&self, probe: &Probe) -> (usize, Option<usize>) {
        let audio = self
            .audio
            .as_deref()
            .and_then(|l| {
                probe.audios.iter().find(|t| t.lang.as_deref().is_some_and(|tl| base_lang(tl) == base_lang(l)))
            })
            .map(|t| t.n)
            .unwrap_or(probe.audio);
        let sub = match &self.sub {
            Some(None) => None,
            Some(Some(lang)) => pick_sub(&probe.subs, Some(&base_lang(lang)), true),
            None => {
                let lang = probe
                    .audios
                    .iter()
                    .find(|t| t.n == audio)
                    .and_then(|t| t.lang.as_deref())
                    .map(base_lang)
                    .unwrap_or_default();
                let foreign = !matches!(lang.as_str(), "" | "en" | "eng" | "und" | "mis" | "zxx");
                if foreign { pick_sub(&probe.subs, Some("english"), true) } else { None }
            }
        };
        (audio, sub.map(|i| &probe.subs[i]).filter(|t| !image_sub(&t.codec)).map(|t| t.n))
    }
}

impl Video {
    fn new(cfg: config::Video, hub: Hub) -> Self {
        let kept =
            std::fs::read(cfg.watch_later_dir.join(KEPT_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        // streams are numbered from the clock, so one from before a restart is never mistaken for a new one
        let state = State { stream: crate::clock::now_ms() / 1000, ..Default::default() };
        Self { cfg, hub, index: Default::default(), state: Mutex::new(state), kept: Mutex::new(kept) }
    }

    /// Whether a video is on the mirror (playing or paused), for routing bare "pause" / "louder".
    pub async fn playing(&self) -> bool {
        self.state.lock().unwrap().page.is_some() || self.ipc(json!(["get_property", "pid"])).await.is_ok()
    }

    pub async fn act(&self, args: &Value) -> String {
        let action = args["action"].as_str().unwrap_or("now");
        let said = self.act_inner(args).await;
        if said.starts_with("error") || said.starts_with("Nothing's playing") {
            return said;
        }
        if matches!(action, "play" | "random" | "resume") {
            STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // a change gets a moment on the glass; questions don't
        match action {
            "volume" | "volume_up" | "volume_down" | "mute" | "unmute" => {
                if let Some(level) = self.level_now().await {
                    crate::pop::level("Video", level);
                }
            }
            "subtitles" | "audio" if !said.contains('?') && !said.starts_with("It's already") => {
                let line = said.trim_end_matches('.').trim_start_matches("Switched to ");
                if line.len() < 48 && !line.contains(". ") {
                    crate::pop::note(&capitalize(line), crate::pop::Kind::Plain);
                }
            }
            _ => {}
        }
        said
    }

    async fn act_inner(&self, args: &Value) -> String {
        let action = args["action"].as_str().unwrap_or("now");
        if action == "play" {
            return self.play(args["query"].as_str().unwrap_or_default(), args["source"].as_str()).await;
        }
        if action == "random" {
            return self
                .random(args["query"].as_str().unwrap_or_default(), args["kind"].as_str().unwrap_or("any"))
                .await;
        }
        if action == "stop" {
            return if self.stop().await {
                "Stopped the video.".into()
            } else {
                "Nothing's playing on the mirror.".into()
            };
        }
        if action == "full_screen" {
            // forget the corner or shelf it was given, so this and later videos fill the glass
            if let Some(w) = WIDGETS.get() {
                let _ = w.configure(WIDGET, "reset", None, None, None);
            }
            if self.state.lock().unwrap().page.is_some() {
                self.hub.send(json!({"t": "show", "scene": "video"}));
                return "The video fills the screen.".into();
            }
            return if self.ipc(json!(["get_property", "pid"])).await.is_ok() {
                "The video fills the screen.".into()
            } else {
                "Nothing's playing; videos will play full screen.".into()
            };
        }
        if action == "mute" || action == "unmute" {
            return self.mute(action == "mute").await;
        }
        if action.starts_with("volume") {
            // a level asked for outright replaces whatever mute put back
            self.state.lock().unwrap().muted_from = None;
        }
        if self.state.lock().unwrap().page.is_some() {
            return self.act_page(action, args).await;
        }
        if self.ipc(json!(["get_property", "pid"])).await.is_err() {
            return "Nothing's playing on the mirror.".into();
        }
        let done = match action {
            "now" => return self.describe().await,
            "tracks" | "audio" | "subtitles" => {
                let tracks = match self.mpv_tracks().await {
                    Ok(t) => t,
                    Err(e) => return format!("error: {e:#}"),
                };
                if action == "tracks" {
                    return tracks_said(&tracks);
                }
                match decide(&tracks, action, args["on"].as_bool(), args["language"].as_str(), false) {
                    Err(said) => return said,
                    Ok(Change::Audio(i)) => {
                        let label = track_label(&tracks.audio[i], i);
                        self.ipc(json!(["set_property", "aid", tracks.audio[i].n]))
                            .await
                            .map(|_| format!("Switched to {label} audio."))
                    }
                    Ok(Change::Sub(None)) => {
                        self.ipc(json!(["set_property", "sid", "no"])).await.map(|_| "Subtitles off.".to_string())
                    }
                    Ok(Change::Sub(Some(i))) => {
                        let label = track_label(&tracks.subs[i], i);
                        match self.ipc(json!(["set_property", "sid", tracks.subs[i].n])).await {
                            Ok(_) => self
                                .ipc(json!(["set_property", "sub-visibility", true]))
                                .await
                                .map(|_| format!("{label} subtitles on.")),
                            Err(e) => Err(e),
                        }
                    }
                }
            }
            "pause" => self.ipc(json!(["set_property", "pause", true])).await.map(|_| "Paused.".to_string()),
            "resume" => self.ipc(json!(["set_property", "pause", false])).await.map(|_| "Playing.".to_string()),
            "next" => self.ipc(json!(["playlist-next", "force"])).await.map(|_| "Next one.".to_string()),
            "previous" => self.ipc(json!(["playlist-prev", "force"])).await.map(|_| "Back one.".to_string()),
            "seek" => {
                let Some(s) = args["seconds"].as_f64().filter(|s| s.is_finite()) else {
                    return "error: seek needs seconds (negative goes back)".into();
                };
                // past the end would end the video: say how much is left instead
                let num = |v: anyhow::Result<Value>| v.ok().and_then(|v| v.as_f64());
                if let (Some(pos), Some(dur)) = (
                    num(self.ipc(json!(["get_property", "time-pos"])).await),
                    num(self.ipc(json!(["get_property", "duration"])).await),
                ) && s > 0.0
                    && pos + s > dur - 5.0
                {
                    return past_end(dur - pos);
                }
                self.ipc(json!(["seek", s, "relative"]))
                    .await
                    .map(|_| if s < 0.0 { "Went back.".into() } else { "Skipped ahead.".into() })
            }
            "volume" | "volume_up" | "volume_down" => {
                let level = if action == "volume" {
                    let Some(level) = args["level"].as_f64().filter(|l| l.is_finite()) else {
                        return "error: volume needs a level from 0 to 100".into();
                    };
                    level
                } else {
                    // a step from where it is, or from where it goes back to when she's done talking
                    let ducked = self.state.lock().unwrap().ducked_from;
                    let now = match ducked {
                        Some(v) => v,
                        None => match self.ipc(json!(["get_property", "volume"])).await {
                            Ok(v) => v.as_f64().unwrap_or(self.cfg.volume),
                            Err(e) => return format!("error: {e:#}"),
                        },
                    };
                    now + if action == "volume_up" { VOLUME_STEP } else { -VOLUME_STEP }
                };
                let level = level.clamp(0.0, 100.0).round();
                // while she's talking the video stays ducked; the new level applies after
                let ducked = {
                    let mut st = self.state.lock().unwrap();
                    st.ducked_from.as_mut().map(|v| *v = level).is_some()
                };
                if ducked {
                    Ok(format!("The video will be at {level} when I'm done."))
                } else {
                    self.ipc(json!(["set_property", "volume", level]))
                        .await
                        .map(|_| format!("The video is at {level}."))
                }
            }
            _ => return ACTIONS.into(),
        };
        done.unwrap_or_else(|e| format!("error: {e:#}"))
    }

    /// The video's own level right now: where it goes back to after ducking, if ducked.
    async fn level_now(&self) -> Option<f64> {
        let (ducked, page) = {
            let st = self.state.lock().unwrap();
            (st.ducked_from, st.page.as_ref().map(|p| p.volume))
        };
        if let Some(v) = ducked.or(page) {
            return Some(v);
        }
        self.ipc(json!(["get_property", "volume"])).await.ok().and_then(|v| v.as_f64())
    }

    /// Mute or unmute the video alone: her voice and the speaker stay as they are. Unmute goes
    /// back to the level it had.
    async fn mute(&self, mute: bool) -> String {
        if !self.playing().await {
            return "Nothing's playing on the mirror.".into();
        }
        let now = self.level_now().await.unwrap_or(self.cfg.volume);
        let level = if mute {
            if now <= 0.0 {
                return "The video's already muted.".into();
            }
            0.0
        } else {
            match self.state.lock().unwrap().muted_from {
                Some(l) => l,
                None if now > 0.0 => return "The video isn't muted.".into(),
                None => self.cfg.volume,
            }
        };
        let done = Box::pin(self.act_inner(&json!({"action": "volume", "level": level}))).await;
        if done.starts_with("error") {
            return done;
        }
        self.state.lock().unwrap().muted_from = mute.then_some(now);
        if mute { "Muted the video.".into() } else { format!("The video's sound is back, at {level}.") }
    }

    async fn play(&self, query: &str, source: Option<&str>) -> String {
        let q = query.trim();
        if q.is_empty() {
            return "error: play needs a query: a show, a YouTube search, or a link".into();
        }
        // something new: what played before a restart isn't to be picked back up any more
        self.forget_kept();
        self.state.lock().unwrap().muted_from = None;
        let link = q.starts_with("http://") || q.starts_with("https://");
        let source = source.unwrap_or(if link { "url" } else { "library" });
        let (items, start, show, said) = match source {
            "url" => (vec![q.to_string()], 0, None, "Playing that.".to_string()),
            "youtube" => (vec![youtube(q)], 0, None, format!("Playing {q} from YouTube.")),
            "library" => match self.find(q).await {
                Ok(Some(p)) => {
                    let said = format!("Playing {}.", spoken_episode(&p.show, &p.files[p.start]));
                    let items = p.files.iter().map(|f| self.url(f)).collect();
                    (items, p.start, Some(p.show), said)
                }
                // asked for a show by name, not a search: no YouTube fallback for "season 3"
                Ok(None) if args_mention_episode(q) => return format!("I couldn't find {q} in the library."),
                // not in the library: say so; YouTube only when asked for (a search for a movie's
                // name plays some trailer or clip, loudly)
                Ok(None) => {
                    return format!("{q} isn't in the library. Ask for it from YouTube if you want a YouTube search.");
                }
                Err(e) => return format!("error: couldn't read the video library ({e:#})"),
            },
            _ => return "error: source must be library, youtube or url".into(),
        };
        self.start(items, start, show, said, source == "library").await
    }

    /// "Play something", "a random episode of the Simpsons", "a random movie".
    async fn random(&self, query: &str, kind: &str) -> String {
        let files = match self.listing().await {
            Ok(f) => f,
            Err(e) => return format!("error: couldn't read the video library ({e:#})"),
        };
        let avoid = self.state.lock().unwrap().show.clone();
        let Some(p) = pick_random(&self.cfg.library_dirs, &files, query, kind, avoid.as_deref(), roll) else {
            return if query.trim().is_empty() {
                "There's nothing like that in the library.".into()
            } else {
                format!("I couldn't find {query} in the library.")
            };
        };
        self.forget_kept();
        self.state.lock().unwrap().muted_from = None;
        let said = format!("Playing {}.", spoken_episode(&p.show, &p.files[p.start]));
        let items = p.files.iter().map(|f| self.url(f)).collect();
        self.start(items, p.start, Some(p.show), said, true).await
    }

    async fn start(
        &self,
        items: Vec<String>,
        start: usize,
        show: Option<String>,
        said: String,
        library: bool,
    ) -> String {
        // the page plays what the browser can decode; YouTube and links stay with mpv
        if self.cfg.page && library {
            self.stop().await;
            if let Some(()) = self.try_page(items.clone(), start, show.clone(), true, Prefs::default()).await {
                return said;
            }
        }
        match self.launch(&items, start, show).await {
            Ok(()) => {
                self.hub.send(json!({"t": "video", "playing": true}));
                said
            }
            Err(e) => format!("error: couldn't start the video ({e:#})"),
        }
    }

    /// Quits mpv, saving where it was. False when nothing was playing.
    pub async fn stop(&self) -> bool {
        self.save_progress().await;
        self.forget_kept();
        if self.state.lock().unwrap().page.take().is_some() {
            {
                let mut st = self.state.lock().unwrap();
                st.show = None;
                st.ducked_from = None;
            }
            self.hub.send(json!({"t": "video_page", "cmd": "stop"}));
            self.hub.send(json!({"t": "dismiss_screen"}));
            self.hub.send(json!({"t": "video", "playing": false}));
            return true;
        }
        let was = self.ipc(json!(["quit"])).await.is_ok();
        let child = self.state.lock().unwrap().child.take();
        if let Some(mut child) = child
            && tokio::time::timeout(Duration::from_secs(3), child.wait()).await.is_err()
        {
            let _ = child.start_kill();
        }
        {
            let mut st = self.state.lock().unwrap();
            st.show = None;
            st.ducked_from = None;
        }
        if was {
            self.hub.send(json!({"t": "video", "playing": false}));
        }
        was
    }

    async fn launch(&self, items: &[String], start: usize, show: Option<String>) -> anyhow::Result<()> {
        self.stop().await;
        let c = &self.cfg;
        let _ = std::fs::create_dir_all(&c.watch_later_dir);
        let mut cmd = Command::new(&c.mpv);
        // warnings and errors still reach the log; --no-terminal would silence them
        cmd.args([
            "--fs",
            "--input-terminal=no",
            "--msg-level=all=warn",
            "--idle=no",
            "--force-window=immediate",
            "--save-position-on-quit",
            // hardware decoding copied back to the GPU: on the Pi 5 the zero-copy path (drm)
            // drew solid blue, drm-copy plays HEVC at ~20% CPU
            "--hwdec=auto-copy-safe",
            "--title=glass-video",
        ])
        .arg(format!("--input-ipc-server={}", c.socket.display()))
        .arg(format!("--watch-later-dir={}", c.watch_later_dir.display()))
        .arg(format!("--volume={}", c.volume))
        .arg(format!("--playlist-start={start}"))
        .arg(format!("--ytdl-format={}", c.youtube_format));
        if !c.ytdl_path.is_empty() {
            cmd.arg(format!("--script-opts=ytdl_hook-ytdl_path={}", c.ytdl_path));
        }
        // mpv writes its messages to stdout, the GPU libraries to stderr: both go to the log
        let log = std::fs::OpenOptions::new().create(true).append(true).open(&c.log_file).ok();
        let out = log.as_ref().and_then(|f| f.try_clone().ok()).map(Stdio::from).unwrap_or_else(Stdio::null);
        let err = log.map(Stdio::from).unwrap_or_else(Stdio::null);
        cmd.args(&c.extra_args).arg("--").args(items).stdin(Stdio::null()).stdout(out).stderr(err).kill_on_drop(false);
        // the panel is this mpv's until its watcher releases it; MPV_GEN holds the claim id, so
        // a newer mpv takes the turn over and this one's watcher goes quiet
        let mine = claim_panel(Cover::Mpv, &c.mpv_before).await;
        MPV_GEN.store(mine, Ordering::SeqCst);
        let child = match cmd.spawn() {
            Ok(child) => child,
            Err(e) => {
                release_panel((Cover::Mpv, mine), crate::web::cover().map(|id| (Cover::Web, id)), &c.mpv_after).await;
                return Err(e).with_context(|| format!("can't run {}", c.mpv));
            }
        };
        {
            let mut st = self.state.lock().unwrap();
            st.child = Some(child);
            st.show = show;
        }
        self.after_mpv(mine);
        // Wait until something is actually playing, so a file that won't open (or a YouTube search
        // with no result) is reported instead of "Playing". A YouTube lookup takes a few seconds;
        // past the deadline it's taken as still loading.
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if self.ipc(json!(["get_property", "playback-time"])).await.is_ok() {
                return Ok(());
            }
            let exited = self.state.lock().unwrap().child.as_mut().and_then(|c| c.try_wait().ok().flatten());
            if exited.is_some() {
                {
                    let mut st = self.state.lock().unwrap();
                    st.child = None;
                    st.show = None;
                }
                bail!(
                    "{}",
                    last_error(&c.log_file).unwrap_or_else(|| format!("mpv quit; see {}", c.log_file.display()))
                );
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(())
    }

    /// Runs `mpv_after` once this mpv is gone (stopped, or done by itself), unless another mpv
    /// took the turn since — and if a web window is still up, the turn passes to it instead, to
    /// restore when that window ends.
    fn after_mpv(&self, mine: u64) {
        let after = self.cfg.mpv_after.clone();
        if after.trim().is_empty() {
            return;
        }
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if MPV_GEN.load(Ordering::SeqCst) != mine {
                    return;
                }
                let gone = get().is_none_or(|v| {
                    let mut st = v.state.lock().unwrap();
                    st.child.as_mut().is_none_or(|c| !matches!(c.try_wait(), Ok(None)))
                });
                if gone {
                    release_panel((Cover::Mpv, mine), crate::web::cover().map(|id| (Cover::Web, id)), &after).await;
                    return;
                }
            }
        });
    }

    async fn describe(&self) -> String {
        let prop = |p: &'static str| async move { self.ipc(json!(["get_property", p])).await.ok() };
        let show = self.state.lock().unwrap().show.clone();
        let title = match (&show, prop("path").await) {
            (Some(show), Some(Value::String(path))) => spoken_episode(show, &path),
            _ => {
                prop("media-title").await.and_then(|t| t.as_str().map(String::from)).unwrap_or_else(|| "a video".into())
            }
        };
        let minutes = |v: Option<Value>| v.and_then(|v| v.as_f64()).map(|s| (s / 60.0).round() as i64);
        let (pos, dur) = (minutes(prop("time-pos").await), minutes(prop("duration").await));
        let paused = prop("pause").await == Some(Value::Bool(true));
        let mut said = format!("{}{title}", if paused { "Paused on " } else { "Playing " });
        // a live stream's duration just follows its position
        if let Some((p, d)) = pos.zip(dur).filter(|(p, d)| p < d) {
            said += &format!(", {p} of {d} minutes in");
        }
        said + "." + &self.mpv_tracks().await.map(|t| tracks_line(&t)).unwrap_or_default()
    }

    /// The episode playing, saved per show, so asking for the show again picks it back up.
    async fn save_progress(&self) {
        let page = self.state.lock().unwrap().page.clone();
        if let Some(p) = &page
            && p.started
        {
            self.save_position(&p.items[p.index], p.pos);
        }
        let Some(show) = self.state.lock().unwrap().show.clone() else { return };
        let path = match page {
            Some(p) if p.started => p.items[p.index].clone(),
            Some(_) => return,
            None => {
                // only a file that's actually playing: mpv skipping past ones it can't open isn't progress
                if self.ipc(json!(["get_property", "playback-time"])).await.is_err() {
                    return;
                }
                let Ok(Value::String(path)) = self.ipc(json!(["get_property", "path"])).await else { return };
                path
            }
        };
        let mut all = self.progress();
        if all.get(&show) == Some(&path) {
            return;
        }
        all.insert(show, path);
        if let Err(e) = std::fs::write(&self.cfg.progress_file, serde_json::to_vec_pretty(&all).unwrap()) {
            tracing::warn!("video: can't save progress to {}: {e}", self.cfg.progress_file.display());
        }
    }

    fn progress(&self) -> HashMap<String, String> {
        std::fs::read(&self.cfg.progress_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Ducks while she's being spoken to and answering, puts it back once she's done (the
    /// follow-up window listens with the video at its level, and ducks again if he talks), stops on
    /// goodnight.
    async fn on_state(&self, state: &str) {
        let prev = std::mem::replace(&mut self.state.lock().unwrap().voice, state.to_string());
        let state = duck_for(&prev, state);
        if self.state.lock().unwrap().page.is_some() {
            match state {
                "listen" | "think" | "speak" => {
                    let mut st = self.state.lock().unwrap();
                    let duck = self.cfg.duck_volume;
                    let Some(p) = st.page.as_mut() else { return };
                    if p.volume <= duck {
                        return;
                    }
                    let was = p.volume;
                    if st.ducked_from.is_none() {
                        st.ducked_from = Some(was);
                    }
                    self.hub.send(json!({"t": "video_page", "volume": duck / 100.0}));
                }
                "ambient" => {
                    let Some(level) = self.state.lock().unwrap().ducked_from.take() else { return };
                    self.hub.send(json!({"t": "video_page", "volume": level / 100.0}));
                }
                "off" => {
                    // stop() stops things; it isn't a predicate. clippy folded it into the guard, where
                    // a `false` reads as "this pattern didn't match" and falls through to `_` -- only
                    // accidentally the old behavior, and wrong the day someone adds an arm.
                    if self.stop().await {
                        tracing::info!("video: stopped for off");
                    }
                }
                _ => {}
            }
            return;
        }
        match state {
            "listen" | "think" | "speak" => {
                if self.state.lock().unwrap().ducked_from.is_some() {
                    return;
                }
                let Ok(Value::Number(n)) = self.ipc(json!(["get_property", "volume"])).await else { return };
                let now = n.as_f64().unwrap_or(self.cfg.volume);
                if now <= self.cfg.duck_volume {
                    return;
                }
                if self.ipc(json!(["set_property", "volume", self.cfg.duck_volume])).await.is_ok() {
                    self.state.lock().unwrap().ducked_from = Some(now);
                }
            }
            "ambient" => {
                let Some(level) = self.state.lock().unwrap().ducked_from.take() else { return };
                let _ = self.ipc(json!(["set_property", "volume", level])).await;
            }
            "off" => {
                // Same as the other "off": stopping is what this command does, not a condition on it.
                if self.stop().await {
                    tracing::info!("video: stopped for off");
                }
            }
            _ => {}
        }
    }

    // ---- the page as the player ----------------------------------------------------------

    /// Plays `items[index]` in the page if the browser can decode it, picking up where it was left
    /// (`resume`). None (and nothing changed) when it can't, so the caller uses mpv.
    async fn try_page(
        &self,
        items: Vec<String>,
        index: usize,
        show: Option<String>,
        resume: bool,
        prefs: Prefs,
    ) -> Option<()> {
        let url = items.get(index)?.clone();
        let probe = match self.probe(&url).await {
            Ok(p) => p,
            Err(e) => {
                tracing::info!("video: can't probe {url} ({e:#}); mpv plays it");
                return None;
            }
        };
        if let Some(why) = &probe.not_page {
            tracing::info!("video: {why}; mpv plays it");
            return None;
        }
        let at = if resume {
            self.positions().get(&url).copied().filter(|&t| t > 5.0 && t < probe.dur - 60.0).unwrap_or(0.0)
        } else {
            0.0
        };
        let (audio, sub) = prefs.apply(&probe);
        let volume = {
            let mut st = self.state.lock().unwrap();
            st.stream += 1;
            st.show = show;
            st.page = Some(Page {
                items,
                index,
                offset: at,
                pos: at,
                dur: probe.dur,
                paused: false,
                volume: self.cfg.volume,
                stream: st.stream,
                audio,
                started: false,
                audios: probe.audios,
                subs: probe.subs,
                sub,
            });
            st.ducked_from.map(|_| self.cfg.duck_volume).unwrap_or(self.cfg.volume)
        };
        let title = self.page_title();
        tracing::info!("video: the page plays {url} from {at:.0} s");
        self.send_stream(volume, probe.aspect, &title);
        // full screen unless the household gave the video a place of its own
        if !placed() {
            self.hub.send(json!({"t": "show", "scene": "video"}));
        }
        self.hub.send(json!({"t": "video", "playing": true}));
        Some(())
    }

    /// Tells the page to (re)load the stream for the current page state.
    fn send_stream(&self, volume: f64, aspect: f64, title: &str) {
        let (page, show) = {
            let st = self.state.lock().unwrap();
            (st.page.clone(), st.show.clone())
        };
        let Some(page) = page else { return };
        let (g, offset, dur, subs) = (page.stream, page.offset, page.dur, page.sub.is_some());
        let audio = page
            .audios
            .iter()
            .position(|t| t.n == page.audio)
            .filter(|_| page.audios.len() > 1)
            .map(|i| track_label(&page.audios[i], i));
        self.keep(Kept { page, show });
        self.hub
            .send(json!({"t": "video_page", "g": g, "src": format!("/video/media?g={g}"), "volume": volume / 100.0,
                             "aspect": aspect, "title": title, "offset": offset, "duration": dur, "audio": audio}));
        if subs {
            tokio::spawn(async move {
                if let Some(v) = get() {
                    v.start_subs(g).await
                }
            });
        }
    }

    /// Sends the page the subtitles for stream `g` (when they're on): where the stream starts in
    /// the file (its keyframe), so cues in file time land on the video's own clock, and a URL for
    /// the cues as WebVTT.
    async fn start_subs(&self, g: u64) {
        let Some(p) = self.state.lock().unwrap().page.clone().filter(|p| p.stream == g) else { return };
        let Some(n) = p.sub else { return };
        let base = self.stream_start(&p.items[p.index], p.offset).await;
        if base.is_none() {
            tracing::warn!("video: can't tell where stream {g} starts; subtitles may be early");
        }
        let still = self.state.lock().unwrap().page.as_ref().is_some_and(|q| q.stream == g && q.sub == Some(n));
        if !still {
            return;
        }
        let label = p.subs.iter().position(|t| t.n == n).map(|i| track_label(&p.subs[i], i));
        self.hub.send(json!({"t": "video_page", "g": g, "subs": format!("/video/subs?g={g}&s={n}"), "base": base.unwrap_or(p.offset), "label": label}));
    }

    /// Where a stream cut at `offset` really starts in the file: the keyframe before it, found the
    /// way `media` cuts (the same seek), with timestamps kept as they are in the file.
    async fn stream_start(&self, url: &str, offset: f64) -> Option<f64> {
        let out = Command::new(&self.cfg.ffmpeg)
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-noaccurate_seek",
                "-ss",
                &format!("{offset:.2}"),
                "-copyts",
                "-i",
                url,
                "-map",
                "0:v:0",
                "-c",
                "copy",
                "-frames:v",
                "1",
                "-f",
                "framecrc",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(Duration::from_secs(15), out).await.ok()?.ok()?;
        framecrc_start(&String::from_utf8_lossy(&out.stdout))
    }

    /// The page's subtitles for stream `g`, track `s`, as WebVTT in the file's own time, read a
    /// few times faster than it plays (the cues are spread through the whole file).
    fn subs(
        &self,
        g: u64,
        s: usize,
    ) -> Option<impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static> {
        let p = self.state.lock().unwrap().page.clone().filter(|p| p.stream == g && p.sub == Some(s))?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.cfg.log_file)
            .ok()
            .map(Stdio::from)
            .unwrap_or_else(Stdio::null);
        let child = Command::new(&self.cfg.ffmpeg)
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-readrate",
                "4",
                "-readrate_initial_burst",
                "60",
                "-noaccurate_seek",
                "-ss",
                &format!("{:.2}", p.offset),
                "-copyts",
                "-i",
                &p.items[p.index],
                "-map",
                &format!("0:s:{s}"),
                "-c:s",
                "webvtt",
                "-f",
                "webvtt",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| tracing::warn!("video: can't run {}: {e}", self.cfg.ffmpeg))
            .ok()?;
        piped(child)
    }

    fn page_title(&self) -> String {
        let st = self.state.lock().unwrap();
        match (&st.show, &st.page) {
            (Some(show), Some(p)) => spoken_episode(show, &p.items[p.index]),
            _ => "a video".into(),
        }
    }

    /// Another file in the playlist: the page if it can, else mpv from there on.
    async fn page_goto(&self, index: usize) -> String {
        self.save_progress().await;
        let (items, show, prefs) = {
            let st = self.state.lock().unwrap();
            let Some(p) = st.page.as_ref() else { return "Nothing's playing on the mirror.".into() };
            (p.items.clone(), st.show.clone(), Prefs::of(p))
        };
        if index >= items.len() {
            self.stop().await;
            return "That was the last one.".into();
        }
        self.state.lock().unwrap().page = None;
        if self.try_page(items.clone(), index, show.clone(), false, prefs).await.is_some() {
            return format!("Playing {}.", self.page_title());
        }
        self.hub.send(json!({"t": "video_page", "cmd": "stop"}));
        self.hub.send(json!({"t": "dismiss_screen"}));
        match self.launch(&items, index, show).await {
            Ok(()) => "Next one.".into(),
            Err(e) => format!("error: couldn't start the video ({e:#})"),
        }
    }

    fn state_show(&self) -> Option<String> {
        self.state.lock().unwrap().show.clone()
    }

    async fn act_page(&self, action: &str, args: &Value) -> String {
        let Some(p) = self.state.lock().unwrap().page.clone() else { return "Nothing's playing on the mirror.".into() };
        match action {
            "now" => {
                let title = self.page_title();
                let mut said = format!("{}{title}", if p.paused { "Paused on " } else { "Playing " });
                let (pos, dur) = ((p.pos / 60.0).round() as i64, (p.dur / 60.0).round() as i64);
                if dur > 0 && pos < dur {
                    said += &format!(", {pos} of {dur} minutes in");
                }
                let muted = if p.volume <= 0.0 { " The video's muted." } else { "" };
                said + "." + muted + &tracks_line(&page_tracks(&p))
            }
            "pause" | "resume" => {
                let pause = action == "pause";
                if let Some(p) = self.state.lock().unwrap().page.as_mut() {
                    p.paused = pause;
                }
                self.hub.send(json!({"t": "video_page", "cmd": if pause { "pause" } else { "play" }}));
                if pause { "Paused.".into() } else { "Playing.".into() }
            }
            "next" => self.page_goto(p.index + 1).await,
            "previous" => {
                // more than a little way in, "previous" means back to the start of this one
                if p.pos > 30.0 || p.index == 0 {
                    self.page_seek(0.0);
                    "Back to the start.".into()
                } else {
                    self.page_goto(p.index - 1).await
                }
            }
            "seek" => {
                let Some(s) = args["seconds"].as_f64().filter(|s| s.is_finite()) else {
                    return "error: seek needs seconds (negative goes back)".into();
                };
                if s > 0.0 && p.pos + s > p.dur - 5.0 {
                    return past_end(p.dur - p.pos);
                }
                self.page_seek((p.pos + s).clamp(0.0, (p.dur - 5.0).max(0.0)));
                if s < 0.0 { "Went back.".into() } else { "Skipped ahead.".into() }
            }
            "volume" | "volume_up" | "volume_down" => {
                let base = self.state.lock().unwrap().ducked_from.unwrap_or(p.volume);
                let level = match action {
                    "volume" => match args["level"].as_f64().filter(|l| l.is_finite()) {
                        Some(l) => l,
                        None => return "error: volume needs a level from 0 to 100".into(),
                    },
                    "volume_up" => base + VOLUME_STEP,
                    _ => base - VOLUME_STEP,
                }
                .clamp(0.0, 100.0)
                .round();
                let ducked = {
                    let mut st = self.state.lock().unwrap();
                    if let Some(p) = st.page.as_mut() {
                        p.volume = level;
                    }
                    st.ducked_from.as_mut().map(|v| *v = level).is_some()
                };
                if ducked {
                    return format!("The video will be at {level} when I'm done.");
                }
                self.hub.send(json!({"t": "video_page", "volume": level / 100.0}));
                format!("The video is at {level}.")
            }
            "tracks" => tracks_said(&page_tracks(&p)),
            "audio" | "subtitles" => {
                let tracks = page_tracks(&p);
                match decide(&tracks, action, args["on"].as_bool(), args["language"].as_str(), true) {
                    Err(said) => said,
                    Ok(change) => self.page_track(&p, &tracks, change).await,
                }
            }
            _ => ACTIONS.into(),
        }
    }

    /// Another audio track (a new stream from where it is) or other subtitles, in the page.
    /// Subtitles drawn as pictures are beyond the page: mpv takes the video over to show them.
    async fn page_track(&self, p: &Page, tracks: &Tracks, change: Change) -> String {
        match change {
            Change::Audio(i) => {
                let n = tracks.audio[i].n;
                if p.audio == n {
                    return format!("It's already in {}.", track_label(&tracks.audio[i], i));
                }
                if let Some(q) = self.state.lock().unwrap().page.as_mut() {
                    q.audio = n;
                }
                self.page_seek(p.pos);
                format!("Switched to {} audio.", track_label(&tracks.audio[i], i))
            }
            Change::Sub(Some(i)) if image_sub(&tracks.subs[i].codec) => {
                let (aid, sid) = (p.audio + 1, tracks.subs[i].n + 1);
                tracing::info!(
                    "video: {} subtitles are pictures; mpv takes it from {:.0} s",
                    track_label(&tracks.subs[i], i),
                    p.pos
                );
                self.page_to_mpv(p, aid, sid).await
            }
            Change::Sub(sub) => {
                let n = sub.map(|i| tracks.subs[i].n);
                let g = {
                    let mut st = self.state.lock().unwrap();
                    let show = st.show.clone();
                    let Some(q) = st.page.as_mut() else { return "Nothing's playing on the mirror.".into() };
                    let changed = q.sub != n;
                    q.sub = n;
                    let g = q.stream;
                    let kept = Kept { page: q.clone(), show };
                    drop(st);
                    self.keep(kept);
                    changed.then_some(g)
                };
                match (g, sub) {
                    (Some(g), Some(_)) => self.start_subs(g).await,
                    (Some(g), None) => self.hub.send(json!({"t": "video_page", "g": g, "subs": null})),
                    (None, _) => {}
                }
                match sub {
                    Some(i) => format!("{} subtitles on.", track_label(&tracks.subs[i], i)),
                    None => "Subtitles off.".into(),
                }
            }
        }
    }

    /// The page's video goes to mpv, from where it is, with these tracks (mpv's ids).
    async fn page_to_mpv(&self, p: &Page, aid: usize, sid: usize) -> String {
        self.save_progress().await;
        let show = self.state_show();
        self.state.lock().unwrap().page = None;
        self.forget_kept();
        self.hub.send(json!({"t": "video_page", "cmd": "stop"}));
        self.hub.send(json!({"t": "dismiss_screen"}));
        if let Err(e) = self.launch(&p.items, p.index, show).await {
            return format!("error: couldn't start the video in mpv ({e:#})");
        }
        self.hub.send(json!({"t": "video", "playing": true}));
        for cmd in [
            json!(["seek", p.pos, "absolute"]),
            json!(["set_property", "aid", aid]),
            json!(["set_property", "sid", sid]),
            json!(["set_property", "sub-visibility", true]),
        ] {
            if let Err(e) = self.ipc(cmd.clone()).await {
                tracing::warn!("video: mpv {cmd}: {e:#}");
            }
        }
        "Those subtitles are pictures, so the video moved to the full-screen player to show them.".into()
    }

    /// mpv's audio and subtitle tracks, and which are on.
    async fn mpv_tracks(&self) -> anyhow::Result<Tracks> {
        let list = self.ipc(json!(["get_property", "track-list"])).await?;
        let visible = self.ipc(json!(["get_property", "sub-visibility"])).await.ok() != Some(Value::Bool(false));
        let mut t = Tracks::default();
        for x in list.as_array().into_iter().flatten() {
            let track = Track {
                n: x["id"].as_u64().unwrap_or(0) as usize,
                lang: x["lang"].as_str().map(String::from),
                title: x["title"].as_str().map(String::from),
                codec: x["codec"].as_str().unwrap_or_default().to_string(),
                forced: x["forced"] == true,
                default: x["default"] == true,
                cues: 0,
            };
            let on = x["selected"] == true;
            match x["type"].as_str() {
                Some("audio") => {
                    if on {
                        t.on_audio = Some(t.audio.len());
                    }
                    t.audio.push(track);
                }
                Some("sub") => {
                    if on && visible {
                        t.on_sub = Some(t.subs.len());
                    }
                    t.subs.push(track);
                }
                _ => {}
            }
        }
        Ok(t)
    }

    /// Restarts the page's stream at `at` seconds into the file.
    fn page_seek(&self, at: f64) {
        let volume = {
            let mut st = self.state.lock().unwrap();
            st.stream += 1;
            let g = st.stream;
            let ducked = st.ducked_from.is_some();
            let Some(p) = st.page.as_mut() else { return };
            p.stream = g;
            p.offset = at;
            p.pos = at;
            p.paused = false;
            if ducked { self.cfg.duck_volume } else { p.volume }
        };
        let title = self.page_title();
        self.send_stream(volume, 0.0, &title);
    }

    /// What the page says about its <video>: `{"t":"video_state","g","time","paused","ended","error"}`.
    fn on_page_report(&'static self, m: &Value) {
        if m["empty"] == true {
            return self.on_empty_page();
        }
        let mut st = self.state.lock().unwrap();
        let Some(p) = st.page.as_mut() else {
            drop(st);
            return self.on_orphan(m);
        };
        if m["g"].as_u64() != Some(p.stream) {
            return;
        }
        if let Some(t) = m["time"].as_f64().filter(|t| t.is_finite()) {
            p.pos = p.offset + t;
            if t > 0.0 {
                p.started = true;
            }
        }
        if let Some(paused) = m["paused"].as_bool() {
            p.paused = paused;
        }
        let next = p.index + 1;
        let (ended, error) = (m["ended"] == true, m["error"].as_str().map(String::from));
        let (items, index, started) = (p.items.clone(), p.index, p.started);
        drop(st);
        if ended {
            tokio::spawn(async move {
                self.page_goto(next).await;
            });
        } else if let Some(e) = error {
            // the probe said yes but the browser said no: mpv takes over from here
            tracing::warn!(
                "video: the page couldn't play {} ({e}){}; mpv plays it",
                items[index],
                if started { " partway" } else { "" }
            );
            tokio::spawn(async move {
                let show = self.state_show();
                self.state.lock().unwrap().page = None;
                self.hub.send(json!({"t": "video_page", "cmd": "stop"}));
                self.hub.send(json!({"t": "dismiss_screen"}));
                if let Err(e) = self.launch(&items, index, show).await {
                    tracing::warn!("video: mpv couldn't either: {e:#}");
                }
            });
        }
    }

    /// The stream for the page: the current file from `offset`, video copied, first-choice audio as
    /// stereo AAC, fragmented MP4 on ffmpeg's stdout. None for an old or unknown stream.
    fn media(
        &self,
        g: u64,
    ) -> Option<impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static> {
        let p = self.state.lock().unwrap().page.clone().filter(|p| p.stream == g)?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.cfg.log_file)
            .ok()
            .map(Stdio::from)
            .unwrap_or_else(Stdio::null);
        let child = Command::new(&self.cfg.ffmpeg)
            // -noaccurate_seek: the copied video can only start on a keyframe, so the audio starts
            // there too; trimming it to the exact second put it seconds out of sync after a seek
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-noaccurate_seek",
                "-ss",
                &format!("{:.2}", p.offset),
                "-i",
                &p.items[p.index],
                "-map",
                "0:v:0",
                "-map",
                &format!("0:a:{}?", p.audio),
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-ac",
                "2",
                "-b:a",
                "160k",
                "-avoid_negative_ts",
                "make_zero",
                "-movflags",
                "frag_keyframe+empty_moov+default_base_moof",
                "-f",
                "mp4",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| tracing::warn!("video: can't run {}: {e}", self.cfg.ffmpeg))
            .ok()?;
        // the page letting go of the response kills ffmpeg
        piped(child)
    }

    /// Asks ffprobe what a file holds, for choosing the player.
    async fn probe(&self, url: &str) -> anyhow::Result<Probe> {
        let out = Command::new(&self.cfg.ffprobe)
            .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name,pix_fmt,profile,width,height:stream_tags=language,title,NUMBER_OF_FRAMES:stream_disposition=default,forced:format=duration",
                   "-of", "json", url])
            .stdin(Stdio::null()).kill_on_drop(true).output();
        let out = tokio::time::timeout(Duration::from_secs(20), out).await.context("ffprobe timed out")??;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(judge(&serde_json::from_slice(&out.stdout)?))
    }

    fn keep(&self, kept: Kept) {
        let _ = std::fs::create_dir_all(&self.cfg.watch_later_dir);
        let path = self.cfg.watch_later_dir.join(KEPT_FILE);
        let tmp = path.with_extension("tmp");
        if let Err(e) =
            std::fs::write(&tmp, serde_json::to_vec(&kept).unwrap()).and_then(|_| std::fs::rename(&tmp, &path))
        {
            tracing::warn!("video: can't save what the page is playing: {e}");
        }
    }

    fn forget_kept(&self) {
        self.kept.lock().unwrap().take();
        let _ = std::fs::remove_file(self.cfg.watch_later_dir.join(KEPT_FILE));
    }

    /// The kiosk connected with no video while one is playing: the page reloaded (a deploy, a
    /// crash) and lost it. It goes on from where it was, as after a glassd restart.
    fn on_empty_page(&'static self) {
        let (volume, paused, at) = {
            let mut st = self.state.lock().unwrap();
            let next = st.stream + 1;
            let Some(p) = st.page.as_mut() else { return };
            p.stream = next;
            p.offset = p.pos;
            p.started = true;
            let kept = (p.volume, p.paused, p.pos);
            st.stream = next;
            kept
        };
        let title = self.page_title();
        tracing::info!("video: the page reloaded; {title} goes on at {at:.0} s");
        self.send_stream(volume, 0.0, &title);
        if paused {
            self.hub.send(json!({"t": "video_page", "cmd": "pause"}));
        }
        if placed() {
            self.hub.send(json!({"t": "dismiss_screen"}));
        } else {
            self.hub.send(json!({"t": "show", "scene": "video"}));
        }
        self.hub.send(json!({"t": "video", "playing": true}));
    }

    /// The page reports a video glassd isn't playing: it outlived a restart. The one it was
    /// playing before is picked back up where the page is; anything else is cleared from full screen,
    /// so what she says matches what's on the glass.
    fn on_orphan(&'static self, m: &Value) {
        let Some(g) = m["g"].as_u64().filter(|&g| g > 0) else { return };
        let kept = {
            let mut kept = self.kept.lock().unwrap();
            if kept.as_ref().is_some_and(|k| k.page.stream == g) { kept.take() } else { None }
        };
        let Some(Kept { mut page, show }) = kept else {
            tracing::info!("video: the page is showing a stream glassd doesn't know ({g}); clearing it");
            self.hub.send(json!({"t": "video_page", "cmd": "stop"}));
            self.hub.send(json!({"t": "dismiss_screen"}));
            return;
        };
        let at = page.offset + m["time"].as_f64().filter(|t| t.is_finite() && *t >= 0.0).unwrap_or(0.0);
        let paused = m["paused"] == true;
        let volume = {
            let mut st = self.state.lock().unwrap();
            st.stream += 1;
            page.stream = st.stream;
            page.offset = at;
            page.pos = at;
            page.paused = paused;
            page.started = true;
            let volume = page.volume;
            st.page = Some(page);
            st.show = show;
            volume
        };
        let title = self.page_title();
        tracing::info!("video: picked {title} back up at {at:.0} s after a restart");
        self.send_stream(volume, 0.0, &title);
        if paused {
            self.hub.send(json!({"t": "video_page", "cmd": "pause"}));
        }
        // the page is still on the full-screen video scene, but this glassd's hub has no record of
        // it: show it again so "put the video in a corner" knows to take it out of full screen; or,
        // if the household placed the video meanwhile, let it go to its spot
        if placed() {
            self.hub.send(json!({"t": "dismiss_screen"}));
        } else {
            self.hub.send(json!({"t": "show", "scene": "video"}));
        }
        self.hub.send(json!({"t": "video", "playing": true}));
    }

    fn positions_file(&self) -> std::path::PathBuf {
        self.cfg.watch_later_dir.join("page.json")
    }

    /// Where the page left each file, for picking it back up (mpv keeps its own).
    fn positions(&self) -> HashMap<String, f64> {
        std::fs::read(self.positions_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_position(&self, url: &str, at: f64) {
        let mut all = self.positions();
        all.insert(url.to_string(), (at * 10.0).round() / 10.0);
        let _ = std::fs::create_dir_all(&self.cfg.watch_later_dir);
        if let Err(e) = std::fs::write(self.positions_file(), serde_json::to_vec_pretty(&all).unwrap()) {
            tracing::warn!("video: can't save positions: {e}");
        }
    }

    /// One request over mpv's JSON IPC; event lines in between are skipped.
    async fn ipc(&self, command: Value) -> anyhow::Result<Value> {
        let talk = async {
            let mut s = UnixStream::connect(&self.cfg.socket).await.context("mpv isn't running")?;
            s.write_all(format!("{}\n", json!({"command": command, "request_id": 1})).as_bytes()).await?;
            let mut lines = BufReader::new(s).lines();
            while let Some(line) = lines.next_line().await? {
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
                if v["request_id"] == 1 {
                    if v["error"] != "success" {
                        bail!("mpv: {}", v["error"]);
                    }
                    return Ok(v["data"].clone());
                }
            }
            bail!("mpv closed the connection")
        };
        tokio::time::timeout(Duration::from_secs(2), talk).await.context("mpv didn't answer")?
    }

    /// Where mpv opens a library file: over sftp from the NAS, or the path itself.
    fn url(&self, path: &str) -> String {
        if self.cfg.url_base.is_empty() {
            return path.to_string();
        }
        format!("{}{}", self.cfg.url_base, strip_volume(path, &self.cfg.strip_prefix))
    }

    async fn find(&self, query: &str) -> anyhow::Result<Option<Pick>> {
        let files = self.listing().await?;
        let progress: HashMap<String, String> = self.progress().into_iter().collect();
        Ok(pick(&self.cfg.library_dirs, &files, query, |show| progress.get(show).cloned(), |f| self.url(f)))
    }

    async fn listing(&self) -> anyhow::Result<Vec<String>> {
        let mut index = self.index.lock().await;
        if let Some((at, files)) = index.as_ref()
            && at.elapsed() < INDEX_TTL
        {
            return Ok(files.clone());
        }
        let c = &self.cfg;
        if c.library_dirs.is_empty() {
            bail!("no [video] library_dirs");
        }
        let script = format!("find {} -type f", c.library_dirs.iter().map(|d| quote(d)).collect::<Vec<_>>().join(" "));
        let mut cmd = if c.library_host.is_empty() {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", &script]);
            cmd
        } else {
            let mut cmd = Command::new("ssh");
            cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", &c.library_host, &script]);
            cmd
        };
        let out = tokio::time::timeout(Duration::from_secs(30), cmd.stdin(Stdio::null()).output())
            .await
            .context("listing timed out")??;
        if !out.status.success() && out.stdout.is_empty() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        let files: Vec<String> =
            String::from_utf8_lossy(&out.stdout).lines().filter(|l| is_video(l)).map(String::from).collect();
        tracing::info!("video: {} files in the library", files.len());
        *index = Some((Instant::now(), files.clone()));
        Ok(files)
    }
}

/// What a voice state means for the video: a wake (listen from rest) and her thinking or speaking
/// duck it ("listen"); listening again after she's answered is her follow-up window, where it's
/// back at its level ("ambient"); listen to listen changes nothing ("").
fn duck_for<'a>(prev: &str, state: &'a str) -> &'a str {
    match (prev, state) {
        ("think" | "speak", "listen") => "ambient",
        ("listen", "listen") => "",
        _ => state,
    }
}

/// Ducking, saving progress, and stopping at goodnight.
async fn follow(hub: Hub) {
    let mut rx = hub.subscribe();
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = tick.tick() => if let Some(v) = get() { v.save_progress().await },
            f = rx.recv() => {
                let text = match f {
                    Ok(Frame::Text(t)) => t,
                    Ok(Frame::Binary(_)) | Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                };
                if !text.contains(r#""t":"state""#) {
                    continue;
                }
                let v: Value = serde_json::from_str(&text).unwrap_or_default();
                if let (Some(video), Some(state)) = (get(), v["state"].as_str()) {
                    video.on_state(state).await;
                }
            }
        }
    }
}

/// mpv's last complaint in its log, minus the GPU probing noise it prints every start.
fn last_error(log: &Path) -> Option<String> {
    let text = std::fs::read(log).ok()?;
    let text = String::from_utf8_lossy(&text[text.len().saturating_sub(4000)..]).into_owned();
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.contains("libcuda") && !l.contains("VDPAU") && !l.starts_with("Exiting"))
        .map(String::from)
}

/// A path as the NAS's SFTP shows it: `strip_prefix` taken off the front; "/volume*" takes off
/// whichever volume it is (DSM's SFTP shows every volume's shared folders at the root).
fn strip_volume<'a>(path: &'a str, prefix: &str) -> &'a str {
    if prefix.is_empty() {
        return path;
    }
    if let Some(stem) = prefix.strip_suffix('*') {
        if let Some(rest) = path.strip_prefix(stem) {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            return &rest[digits..];
        }
        return path;
    }
    path.strip_prefix(prefix).unwrap_or(path)
}

/// Asked to skip past the end: how much is left, rather than ending the video.
fn past_end(left: f64) -> String {
    let m = (left / 60.0).floor() as i64;
    if m >= 1 {
        format!("That's past the end: there's only {m} minute{} left.", if m == 1 { "" } else { "s" })
    } else {
        "That's past the end: it's nearly over.".into()
    }
}

fn youtube(q: &str) -> String {
    format!("ytdl://ytsearch1:{q}")
}

fn is_video(path: &str) -> bool {
    let lower = path.to_lowercase();
    !lower.contains("/@eadir/")
        && !lower.contains("sample")
        && Path::new(&lower).extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXT.contains(&e))
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Lowercase words, punctuation as spaces, spelled-out numbers as digits.
fn words(s: &str) -> Vec<String> {
    const NUMBERS: [&str; 21] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    s.to_lowercase()
        .replace('\'', "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| NUMBERS.iter().position(|n| *n == w).map(|n| n.to_string()).unwrap_or_else(|| w.to_string()))
        .collect()
}

/// Season and episode from a file name: S01E02, s1e2 or 1x02.
fn episode(name: &str) -> Option<(u32, u32)> {
    let lower = name.to_lowercase();
    let b = lower.as_bytes();
    let digits = |from: usize| {
        let end = (from..b.len()).find(|&i| !b[i].is_ascii_digit()).unwrap_or(b.len());
        (end > from && end - from <= 3)
            .then(|| (lower[from..end].parse::<u32>().ok(), end))
            .and_then(|(n, e)| n.map(|n| (n, e)))
    };
    for i in 0..b.len() {
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        if b[i] == b's'
            && boundary
            && let Some((s, end)) = digits(i + 1)
            && end < b.len()
            && b[end] == b'e'
            && let Some((e, _)) = digits(end + 1)
        {
            return Some((s, e));
        }
        if b[i].is_ascii_digit()
            && boundary
            && let Some((s, end)) = digits(i)
            && end < b.len()
            && b[end] == b'x'
            && let Some((e, after)) = digits(end + 1)
            && (after == b.len() || !b[after].is_ascii_alphanumeric())
        {
            return Some((s, e));
        }
    }
    None
}

/// "season 2 episode 3", "s2e3", "episode 5": the numbers asked for, and the words left for the show.
fn wanted(query: &str) -> (Option<u32>, Option<u32>, Vec<String>) {
    const FILLER: [&str; 16] = [
        "play", "watch", "put", "on", "the", "mirror", "some", "of", "a", "an", "show", "from", "library", "please",
        "start", "resume",
    ];
    let ws = words(query);
    let (mut season, mut ep, mut rest) = (None, None, vec![]);
    let mut i = 0;
    while i < ws.len() {
        let w = ws[i].as_str();
        let next = ws.get(i + 1).and_then(|n| n.parse::<u32>().ok());
        if (w == "season" || w == "series") && next.is_some() {
            season = next;
            i += 2;
            continue;
        }
        if (w == "episode" || w == "ep") && next.is_some() {
            ep = next;
            i += 2;
            continue;
        }
        if let Some((s, e)) = episode(w) {
            (season, ep) = (Some(s), Some(e));
        } else if !FILLER.contains(&w) {
            rest.push(w.to_string());
        }
        i += 1;
    }
    (season, ep, rest)
}

fn args_mention_episode(q: &str) -> bool {
    let (s, e, _) = wanted(q);
    s.is_some() || e.is_some()
}

/// The show a file is in: the folder right under a library dir.
fn show_of<'a>(dirs: &[String], file: &'a str) -> Option<&'a str> {
    dirs.iter()
        .find_map(|d| file.strip_prefix(d.trim_end_matches('/'))?.strip_prefix('/')?.split('/').next())
        .filter(|s| !s.contains('.') || s.contains(' '))
}

/// A show's (or movie's) files in order: by season and episode, then name.
fn episodes_of(dirs: &[String], files: &[String], show: &str) -> Vec<String> {
    let mut eps: Vec<&String> = files.iter().filter(|f| show_of(dirs, f) == Some(show)).collect();
    let key = |f: &str| episode(f.rsplit('/').next().unwrap_or(f)).unwrap_or((999, 0));
    eps.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| a.cmp(b)));
    eps.into_iter().cloned().collect()
}

/// Something at random: a random episode of the show asked for, or with no show, a random title
/// (each show or movie counts once, however many episodes it has) of the kind asked for, then a
/// random episode of it. `avoid` is what's on now, so "something else" is something else. `roll`
/// gives 0..n.
fn pick_random(
    dirs: &[String],
    files: &[String],
    query: &str,
    kind: &str,
    avoid: Option<&str>,
    mut roll: impl FnMut(usize) -> usize,
) -> Option<Pick> {
    let show = if words(query).is_empty() {
        let mut titles: Vec<&str> = files
            .iter()
            .filter(|f| match kind {
                "movie" => is_movie_dir(dirs, f),
                "show" => !is_movie_dir(dirs, f),
                _ => true,
            })
            .filter_map(|f| show_of(dirs, f))
            .collect();
        titles.sort();
        titles.dedup();
        if titles.len() > 1 {
            titles.retain(|t| Some(*t) != avoid);
        }
        if titles.is_empty() {
            return None;
        }
        titles[roll(titles.len())].to_string()
    } else {
        pick(dirs, files, query, |_| None, |f| f.to_string())?.show
    };
    let files = episodes_of(dirs, files, &show);
    if files.is_empty() {
        return None;
    }
    let start = roll(files.len());
    Some(Pick { show, files, start })
}

/// Whether a file lives under a movies folder ("/volume2/Media2/Movies").
fn is_movie_dir(dirs: &[String], file: &str) -> bool {
    dirs.iter().any(|d| file.starts_with(d.trim_end_matches('/')) && d.to_lowercase().contains("movie"))
}

/// A cheap random number 0..n, from the clock: enough for "play something".
fn roll(n: usize) -> usize {
    use std::time::{SystemTime, UNIX_EPOCH};
    static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut x = SEED.load(std::sync::atomic::Ordering::Relaxed)
        ^ SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
        | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, std::sync::atomic::Ordering::Relaxed);
    (x % n.max(1) as u64) as usize
}

/// Chooses the show by word overlap with the request, orders its episodes, and starts at the
/// episode asked for, else the one last played, else the first.
fn pick(
    dirs: &[String],
    files: &[String],
    query: &str,
    last: impl Fn(&str) -> Option<String>,
    url: impl Fn(&str) -> String,
) -> Option<Pick> {
    let (season, ep, rest) = wanted(query);
    if rest.is_empty() {
        return None;
    }
    let mut shows: Vec<&str> = files.iter().filter_map(|f| show_of(dirs, f)).collect();
    shows.sort();
    shows.dedup();
    let joined = rest.join(" ");
    let score = |show: &str| {
        let sw = words(show);
        let text = sw.join(" ");
        let hits = rest.iter().filter(|w| sw.contains(w)).count();
        let mut s = hits as f64 / rest.len() as f64;
        if format!(" {text} ").contains(&format!(" {joined} ")) {
            s += 1.0;
        }
        // a shorter name wins a tie: "fallout" over "fallout new vegas lets play"
        s - sw.len() as f64 * 0.001
    };
    let (show, best) = shows.iter().map(|s| (*s, score(s))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    if best < 0.5 {
        return None;
    }
    let files = episodes_of(dirs, files, show);
    let key = |f: &str| episode(f.rsplit('/').next().unwrap_or(f)).unwrap_or((999, 0));
    let start = match (season, ep) {
        (None, None) => last(show).and_then(|saved| files.iter().position(|f| url(f) == saved)).unwrap_or(0),
        (s, e) => files.iter().position(|f| {
            let (fs, fe) = key(f);
            s.is_none_or(|s| s == fs) && e.is_none_or(|e| e == fe)
        })?,
    };
    Some(Pick { show: show.to_string(), files, start })
}

/// A show's folder name as you'd say it: "Cyberpunk - Edgerunners - S01 - DUAL 1080p WEB H.264
/// -NanDesuKa (NF)" is "Cyberpunk - Edgerunners". Cut at the first season tag, quality, source or
/// release-group bit; a name that would come out empty stays as it was.
fn clean_show(name: &str) -> String {
    const TAGS: [&str; 16] = [
        "dual", "web", "web-dl", "webrip", "bluray", "brrip", "bdrip", "hdtv", "x264", "x265", "h.264", "h.265",
        "h264", "hevc", "remux", "complete",
    ];
    let mut kept: Vec<&str> = Vec::new();
    for w in name.split_whitespace() {
        let l = w.to_lowercase();
        let season = l.len() >= 3 && l.starts_with('s') && l[1..3].chars().all(|c| c.is_ascii_digit());
        let quality = ["480p", "576p", "720p", "1080p", "2160p", "4k"].iter().any(|q| l.contains(q));
        if season || quality || TAGS.contains(&l.as_str()) || w.starts_with('[') || (w.starts_with('-') && w.len() > 1)
        {
            break;
        }
        kept.push(w);
    }
    while kept.last().is_some_and(|w| *w == "-" || *w == "\u{2013}") {
        kept.pop();
    }
    if kept.is_empty() { name.to_string() } else { kept.join(" ") }
}

fn spoken_episode(show: &str, path: &str) -> String {
    let show = &clean_show(show);
    let name = path.rsplit('/').next().unwrap_or(path);
    match episode(name) {
        Some((s, e)) => format!("{show}, season {s} episode {e}"),
        None => show.to_string(),
    }
}

// ---- audio and subtitle tracks --------------------------------------------------------------

/// An audio or subtitle track of what's playing: from ffprobe for the page, mpv's track-list for mpv.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Track {
    /// mpv's track id, or for the page its number among the file's tracks of that kind (0:a:N, 0:s:N).
    n: usize,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    forced: bool,
    #[serde(default)]
    default: bool,
    /// How many subtitles it holds (mkvmerge's statistics), when the file says: of two tracks in
    /// one language, the fuller is the dialogue and the other only signs.
    #[serde(default)]
    cues: u64,
}

/// Both kinds of track, and which are on (indexes into the lists).
#[derive(Debug, Default)]
struct Tracks {
    audio: Vec<Track>,
    subs: Vec<Track>,
    on_audio: Option<usize>,
    on_sub: Option<usize>,
}

/// A change of track the request comes to (indexes into `Tracks`' lists).
#[derive(Debug, PartialEq)]
enum Change {
    Audio(usize),
    Sub(Option<usize>),
}

/// Language names as asked for, other names for them, and the tags files carry (ISO 639-1 and -2).
const LANGUAGES: [(&str, &[&str], &[&str]); 35] = [
    ("English", &[], &["en", "eng"]),
    ("Japanese", &[], &["ja", "jpn"]),
    ("Spanish", &["castilian", "latino"], &["es", "spa"]),
    ("French", &[], &["fr", "fre", "fra"]),
    ("German", &[], &["de", "ger", "deu"]),
    ("Italian", &[], &["it", "ita"]),
    ("Portuguese", &["brazilian"], &["pt", "por"]),
    ("Russian", &[], &["ru", "rus"]),
    ("Chinese", &["mandarin"], &["zh", "chi", "zho", "cmn"]),
    ("Cantonese", &[], &["yue"]),
    ("Korean", &[], &["ko", "kor"]),
    ("Hindi", &[], &["hi", "hin"]),
    ("Arabic", &[], &["ar", "ara"]),
    ("Dutch", &["flemish"], &["nl", "dut", "nld"]),
    ("Swedish", &[], &["sv", "swe"]),
    ("Norwegian", &[], &["no", "nor", "nob", "nno"]),
    ("Danish", &[], &["da", "dan"]),
    ("Finnish", &[], &["fi", "fin"]),
    ("Polish", &[], &["pl", "pol"]),
    ("Turkish", &[], &["tr", "tur"]),
    ("Hebrew", &[], &["he", "heb"]),
    ("Thai", &[], &["th", "tha"]),
    ("Vietnamese", &[], &["vi", "vie"]),
    ("Indonesian", &[], &["id", "ind"]),
    ("Malay", &[], &["ms", "may", "msa"]),
    ("Filipino", &["tagalog"], &["tl", "tgl", "fil"]),
    ("Greek", &[], &["el", "gre", "ell"]),
    ("Czech", &[], &["cs", "cze", "ces"]),
    ("Hungarian", &[], &["hu", "hun"]),
    ("Romanian", &[], &["ro", "rum", "ron"]),
    ("Ukrainian", &[], &["uk", "ukr"]),
    ("Persian", &["farsi"], &["fa", "per", "fas"]),
    ("Catalan", &[], &["ca", "cat"]),
    ("Icelandic", &[], &["is", "ice", "isl"]),
    ("Croatian", &[], &["hr", "hrv", "scr"]),
];

/// Words in a request that aren't the language or track asked for.
const TRACK_FILLER: [&str; 24] = [
    "subtitles",
    "subtitle",
    "subs",
    "sub",
    "captions",
    "audio",
    "track",
    "tracks",
    "language",
    "the",
    "in",
    "to",
    "on",
    "switch",
    "change",
    "put",
    "dub",
    "dubbed",
    "version",
    "please",
    "with",
    "use",
    "into",
    "spoken",
];

/// "en-US" is "en".
fn base_lang(code: &str) -> String {
    code.split(['-', '_']).next().unwrap_or_default().trim().to_lowercase()
}

fn language_name(code: &str) -> Option<&'static str> {
    let c = base_lang(code);
    LANGUAGES.iter().find(|(_, _, codes)| codes.contains(&c.as_str())).map(|(name, _, _)| *name)
}

/// The tags a request means: "Japanese", "english subtitles", or a tag itself ("jpn").
fn asked_codes(q: &str) -> Vec<&'static str> {
    let ws = words(q);
    let tag = q.trim().to_lowercase();
    LANGUAGES
        .iter()
        .filter(|(name, other, codes)| {
            codes.contains(&tag.as_str()) || ws.iter().any(|w| *w == name.to_lowercase() || other.contains(&w.as_str()))
        })
        .flat_map(|(_, _, codes)| codes.iter().copied())
        .collect()
}

/// Whether a track is the one asked for: by language, else by words of its title ("commentary").
fn track_matches(t: &Track, q: &str) -> bool {
    let codes = asked_codes(q);
    if !codes.is_empty() {
        return t.lang.as_deref().is_some_and(|l| codes.contains(&base_lang(l).as_str()));
    }
    let want: Vec<String> = words(q).into_iter().filter(|w| !TRACK_FILLER.contains(&w.as_str())).collect();
    let title = words(t.title.as_deref().unwrap_or_default());
    !want.is_empty() && want.iter().all(|w| title.contains(w))
}

/// A track as she'd say it: "Japanese", "English (Signs & Songs)", "track 2".
fn track_label(t: &Track, i: usize) -> String {
    let name = t
        .lang
        .as_deref()
        .and_then(language_name)
        .map(String::from)
        .or_else(|| t.lang.clone().filter(|l| !l.is_empty() && l != "und"));
    let title = t.title.as_deref().map(str::trim).filter(|s| !s.is_empty()).filter(|s| {
        name.as_deref().is_none_or(|n| !s.eq_ignore_ascii_case(n))
            && t.lang.as_deref().is_none_or(|l| !s.eq_ignore_ascii_case(l))
    });
    match (name, title) {
        (Some(n), Some(ti)) => format!("{n} ({ti})"),
        (Some(n), None) if t.forced => format!("{n} (forced)"),
        (Some(n), None) => n,
        (None, Some(ti)) => ti.to_string(),
        (None, None) => format!("track {}", i + 1),
    }
}

/// Every track's label once, in order: "Japanese and English".
fn track_list(ts: &[Track]) -> String {
    let mut labels: Vec<String> = Vec::new();
    for (i, t) in ts.iter().enumerate() {
        let l = track_label(t, i);
        if !labels.contains(&l) {
            labels.push(l);
        }
    }
    // a long list is a mouthful: the first several and how many more
    const SAID: usize = 8;
    if labels.len() > SAID {
        let more = labels.len() - SAID;
        labels.truncate(SAID);
        labels.push(format!("{more} more"));
    }
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    match labels.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Subtitles drawn as pictures (Blu-ray, DVD): mpv can show them, the page can't.
fn image_sub(codec: &str) -> bool {
    matches!(
        codec,
        "hdmv_pgs_subtitle"
            | "pgssub"
            | "dvd_subtitle"
            | "dvdsub"
            | "dvb_subtitle"
            | "dvbsub"
            | "xsub"
            | "dvb_teletext"
    )
}

/// Signs-and-songs or forced subtitles: only the bits of foreign text, not the dialogue.
fn partial_sub(t: &Track) -> bool {
    let title = t.title.as_deref().unwrap_or_default().to_lowercase();
    t.forced || title.contains("sign") || title.contains("song") || title.contains("forced")
}

/// The subtitles to show: those asked for (else English, else the default, else the first), the
/// film's over a commentary's, whole dialogue over signs-and-songs and over captions for the deaf (SDH), text over pictures when
/// `text` (the page), then the default, then the fullest.
fn pick_sub(subs: &[Track], q: Option<&str>, text: bool) -> Option<usize> {
    let rank = |i: &usize| {
        let t = &subs[*i];
        let title = words(t.title.as_deref().unwrap_or_default());
        let sdh = title.iter().any(|w| matches!(w.as_str(), "sdh" | "cc" | "hearing"));
        let asked = q.unwrap_or_default().to_lowercase();
        let asked_sdh = asked.contains("sdh") || asked.contains("hearing");
        let commentary = title.iter().any(|w| w.starts_with("comment"));
        (
            commentary != asked.contains("comment"),
            partial_sub(t),
            text && image_sub(&t.codec),
            sdh != asked_sdh,
            !t.default,
            std::cmp::Reverse(t.cues),
            *i,
        )
    };
    let best = |q: &str| (0..subs.len()).filter(|i| track_matches(&subs[*i], q)).min_by_key(rank);
    match q {
        Some(q) => best(q),
        None => best("english").or_else(|| (0..subs.len()).min_by_key(rank)),
    }
}

/// What a subtitles / audio request comes to, or what to say instead (an error: nothing changes).
fn decide(t: &Tracks, action: &str, on: Option<bool>, language: Option<&str>, text: bool) -> Result<Change, String> {
    let language = language.map(str::trim).filter(|l| !l.is_empty());
    match action {
        "audio" => {
            if t.audio.is_empty() {
                return Err("error: this video has no audio track to switch".into());
            }
            let Some(q) = language else {
                // "switch the audio": the next one
                if t.audio.len() < 2 {
                    return Err(format!("error: there's only one audio track ({})", track_label(&t.audio[0], 0)));
                }
                return Ok(Change::Audio(t.on_audio.map(|i| (i + 1) % t.audio.len()).unwrap_or(0)));
            };
            let commentary = q.to_lowercase().contains("comment");
            let found = (0..t.audio.len()).filter(|i| track_matches(&t.audio[*i], q)).min_by_key(|i| {
                let a = &t.audio[*i];
                let is_commentary = a.title.as_deref().unwrap_or_default().to_lowercase().contains("comment");
                (is_commentary != commentary, !a.default, *i)
            });
            match found {
                Some(i) => Ok(Change::Audio(i)),
                None => Err(format!("error: there's no {q} audio; this one has {}", track_list(&t.audio))),
            }
        }
        "subtitles" => {
            if on == Some(false) {
                return Ok(Change::Sub(None));
            }
            if t.subs.is_empty() {
                return Err("error: this video has no subtitles".into());
            }
            // "subtitles on" with some already chosen: those
            if language.is_none()
                && let Some(i) = t.on_sub
            {
                return Ok(Change::Sub(Some(i)));
            }
            match pick_sub(&t.subs, language, text) {
                Some(i) => Ok(Change::Sub(Some(i))),
                None => Err(format!(
                    "error: there are no {} subtitles; this one has {}",
                    language.unwrap_or_default(),
                    track_list(&t.subs)
                )),
            }
        }
        _ => Err(format!("error: unknown track action {action}")),
    }
}

/// What's on, for "now": "In Japanese with English subtitles." Empty when there's nothing to choose.
fn tracks_line(t: &Tracks) -> String {
    let audio = t.on_audio.filter(|_| t.audio.len() > 1).map(|i| track_label(&t.audio[i], i));
    let sub = t.on_sub.map(|i| track_label(&t.subs[i], i));
    match (audio, sub) {
        (Some(a), Some(s)) => format!(" In {a} with {s} subtitles."),
        (Some(a), None) => format!(" In {a}."),
        (None, Some(s)) => format!(" {s} subtitles are on."),
        (None, None) => String::new(),
    }
}

/// "What languages does this have?"
fn tracks_said(t: &Tracks) -> String {
    let audio = if t.audio.is_empty() {
        "No audio tracks.".to_string()
    } else {
        let on = t.on_audio.map(|i| format!(", playing {}", track_label(&t.audio[i], i))).unwrap_or_default();
        format!("Audio: {}{on}.", track_list(&t.audio))
    };
    let subs = if t.subs.is_empty() {
        "No subtitles.".to_string()
    } else {
        let on = match t.on_sub {
            Some(i) => format!(", showing {}", track_label(&t.subs[i], i)),
            None => ", all off".into(),
        };
        format!("Subtitles: {}{on}.", track_list(&t.subs))
    };
    format!("{audio} {subs}")
}

/// A track from ffprobe's JSON for one stream (`n`: its number among streams of its kind).
fn probe_track(s: &Value, n: usize) -> Track {
    Track {
        n,
        lang: s["tags"]["language"].as_str().map(String::from),
        title: s["tags"]["title"].as_str().map(String::from),
        codec: s["codec_name"].as_str().unwrap_or_default().to_string(),
        forced: s["disposition"]["forced"] == 1,
        default: s["disposition"]["default"] == 1,
        cues: s["tags"]["NUMBER_OF_FRAMES"].as_str().and_then(|n| n.parse().ok()).unwrap_or(0),
    }
}

/// The first video packet's decode time in `framecrc` output: where a stream cut there starts.
fn framecrc_start(out: &str) -> Option<f64> {
    let tb = out.lines().find_map(|l| l.strip_prefix("#tb 0:"))?.trim();
    let (num, den) = tb.split_once('/')?;
    let (num, den): (f64, f64) = (num.trim().parse().ok()?, den.trim().parse().ok()?);
    let line = out.lines().find(|l| !l.starts_with('#') && !l.trim().is_empty())?;
    let dts: f64 = line.split(',').nth(1)?.trim().parse().ok()?;
    Some(dts * num / den)
}

/// A child's stdout as a body stream; the child rides along, so letting go of the response kills it.
fn piped(
    mut child: Child,
) -> Option<impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static> {
    let out = child.stdout.take()?;
    Some(futures_util::stream::unfold(Some((child, out, vec![0u8; 64 * 1024])), |state| async move {
        let (child, mut out, mut buf) = state?;
        match out.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => Some((Ok(axum::body::Bytes::copy_from_slice(&buf[..n])), Some((child, out, buf)))),
            Err(e) => Some((Err(e), None)),
        }
    }))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{Cover, HandBack, hand_back};

    #[test]
    fn the_panel_turn_passes_to_the_last_cover() {
        let (web, mpv) = (Cover::Web, Cover::Mpv);
        let cast = Cover::Cast;
        // the owner with nothing else over the glass straightens the panel
        assert_eq!(hand_back(Some((web, 1)), (web, 1), None), HandBack::Restore);
        // mpv ends while a page is still up: the turn passes to the window, which restores when it ends
        assert_eq!(hand_back(Some((mpv, 2)), (mpv, 2), Some((web, 4))), HandBack::Pass((web, 4)));
        // a window replaced by a newer one: the newer claim holds the turn, this release is silent
        assert_eq!(hand_back(Some((web, 6)), (web, 1), Some((mpv, 2))), HandBack::Nothing);
        // nothing claimed the panel (a restart cleared it): releasing an old claim touches nothing
        assert_eq!(hand_back(None, (web, 1), None), HandBack::Nothing);
        // a sender's picture comes down while mpv still has the screen: mpv's turn stands, so the
        // panel stays turned for it rather than being flattened out from under it
        assert_eq!(hand_back(Some((cast, 7)), (cast, 7), Some((mpv, 3))), HandBack::Pass((mpv, 3)));
        // and with nothing else up, the same release straightens the panel back for the page
        assert_eq!(hand_back(Some((cast, 7)), (cast, 7), None), HandBack::Restore);
        // a sender that was hung up on after a newer session took the turn leaves it alone
        assert_eq!(hand_back(Some((cast, 9)), (cast, 7), None), HandBack::Nothing);
    }

    #[test]
    fn the_video_ducks_for_a_wake_and_her_answer_and_comes_back_for_the_follow_up() {
        let mut prev = "ambient".to_string();
        let mut seen = vec![];
        for state in ["listen", "think", "speak", "listen", "listen", "think", "speak", "listen", "ambient"] {
            seen.push(super::duck_for(&prev, state));
            prev = state.into();
        }
        assert_eq!(seen, ["listen", "think", "speak", "ambient", "", "think", "speak", "ambient", "ambient"]);
    }

    #[test]
    fn tracks_are_picked_by_language() {
        use super::*;
        let t = |n, lang: &str, title: Option<&str>, codec: &str| Track {
            n,
            lang: Some(lang.into()),
            title: title.map(String::from),
            codec: codec.into(),
            ..Default::default()
        };
        let tracks = Tracks {
            audio: vec![
                t(0, "jpn", None, "flac"),
                t(1, "eng", Some("English"), "ac3"),
                t(2, "eng", Some("Commentary"), "ac3"),
            ],
            subs: vec![
                t(0, "eng", Some("Signs & Songs"), "ass"),
                t(1, "eng", None, "hdmv_pgs_subtitle"),
                t(2, "eng", Some("Full"), "subrip"),
                t(3, "fre", None, "subrip"),
            ],
            on_audio: Some(0),
            on_sub: None,
        };
        assert_eq!(
            decide(&tracks, "audio", None, Some("English"), true),
            Ok(Change::Audio(1)),
            "the dub, not the commentary"
        );
        assert_eq!(decide(&tracks, "audio", None, Some("the commentary"), true), Ok(Change::Audio(2)));
        assert_eq!(decide(&tracks, "audio", None, Some("japanese audio"), true), Ok(Change::Audio(0)));
        assert_eq!(decide(&tracks, "audio", None, None, true), Ok(Change::Audio(1)), "switch the audio: the next one");
        assert!(
            decide(&tracks, "audio", None, Some("Spanish"), true)
                .unwrap_err()
                .contains("Japanese, English and English (Commentary)")
        );
        assert_eq!(
            decide(&tracks, "subtitles", Some(true), None, true),
            Ok(Change::Sub(Some(2))),
            "full text English for the page"
        );
        assert_eq!(
            decide(&tracks, "subtitles", Some(true), None, false),
            Ok(Change::Sub(Some(1))),
            "mpv draws pictures too"
        );
        assert_eq!(decide(&tracks, "subtitles", None, Some("french"), true), Ok(Change::Sub(Some(3))));
        assert_eq!(decide(&tracks, "subtitles", None, Some("fre"), true), Ok(Change::Sub(Some(3))));
        assert_eq!(decide(&tracks, "subtitles", Some(false), None, true), Ok(Change::Sub(None)));
        assert!(
            decide(&tracks, "subtitles", None, Some("German"), true)
                .unwrap_err()
                .starts_with("error: there are no German subtitles")
        );
        let fuller = vec![
            Track { cues: 256, ..t(0, "eng", None, "subrip") },
            Track { cues: 328, ..t(1, "eng", None, "subrip") },
            Track { cues: 420, ..t(2, "eng", Some("SDH"), "subrip") },
        ];
        assert_eq!(pick_sub(&fuller, None, true), Some(1), "the fullest, not the SDH");
        assert_eq!(pick_sub(&fuller, Some("english sdh"), true), Some(2));
        let french = vec![
            Track { cues: 900, ..t(0, "fre", Some("Commentary"), "subrip") },
            Track { cues: 300, ..t(1, "fre", None, "subrip") },
        ];
        assert_eq!(pick_sub(&french, Some("French"), true), Some(1), "the film's, not the commentary's");
        let many: Vec<Track> = ["eng", "fre", "ger", "spa", "ita", "por", "dut", "swe", "nor", "dan"]
            .iter()
            .enumerate()
            .map(|(i, l)| t(i, l, None, "subrip"))
            .collect();
        assert_eq!(
            track_list(&many),
            "English, French, German, Spanish, Italian, Portuguese, Dutch, Swedish and 2 more"
        );
        assert_eq!(track_label(&tracks.subs[0], 0), "English (Signs & Songs)");
        assert_eq!(track_label(&tracks.audio[1], 1), "English");
        assert_eq!(track_label(&Track { lang: Some("en-US".into()), ..Default::default() }, 0), "English");
        assert_eq!(track_label(&Track::default(), 4), "track 5");
        // "switch it to Italian" isn't Italian twice over, nor "it" Italian by itself
        assert!(
            asked_codes("switch it to japanese").contains(&"jpn")
                && !asked_codes("switch it to japanese").contains(&"ita")
        );
        let on = Tracks { on_audio: Some(0), on_sub: Some(2), ..tracks };
        assert_eq!(tracks_line(&on), " In Japanese with English (Full) subtitles.");
        assert_eq!(
            decide(&on, "subtitles", Some(true), None, true),
            Ok(Change::Sub(Some(2))),
            "on keeps the ones chosen"
        );
        assert!(tracks_said(&on).starts_with("Audio: Japanese, English and English (Commentary), playing Japanese."));
    }
    #[test]
    fn a_cut_stream_starts_at_its_keyframe() {
        let out = "#tb 0: 1/1000\n#media_type 0: video\n0,       9917,      10000,       41,     3353, 0x15376e04\n";
        assert_eq!(super::framecrc_start(out), Some(9.917));
        assert_eq!(super::framecrc_start("#tb 0: 1/90000\n0, 900000, 903003, 3003, 1, 0x0\n"), Some(10.0));
    }

    #[test]
    fn random_picks_by_title_and_kind_and_skip_whats_on() {
        let dirs = vec!["/v1/Shows".to_string(), "/v2/Movies".to_string()];
        let files: Vec<String> = [
            "/v1/Shows/The Simpsons/S01E01.mkv",
            "/v1/Shows/The Simpsons/S01E02.mkv",
            "/v1/Shows/Firefly/S01E01.mkv",
            "/v2/Movies/Aliens (1986)/Aliens.mkv",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let movie = super::pick_random(&dirs, &files, "", "movie", None, |_| 0).unwrap();
        assert_eq!(movie.show, "Aliens (1986)");
        let show = super::pick_random(&dirs, &files, "", "show", Some("Firefly"), |_| 0).unwrap();
        assert_eq!(show.show, "The Simpsons");
        let ep = super::pick_random(&dirs, &files, "simpsons", "any", None, |n| n - 1).unwrap();
        assert_eq!((ep.show.as_str(), ep.start, ep.files.len()), ("The Simpsons", 1, 2));
        assert!(super::pick_random(&dirs, &files, "bluey", "any", None, |_| 0).is_none());
        assert!((0..50).all(|_| super::roll(3) < 3));
    }

    #[test]
    fn library_paths_lose_whichever_volume_and_skips_past_the_end_are_refused() {
        assert_eq!(
            super::strip_volume("/volume2/Media2/Movies/Aliens (1986)/a.mkv", "/volume*"),
            "/Media2/Movies/Aliens (1986)/a.mkv"
        );
        assert_eq!(super::strip_volume("/volume1/Media/Shows/x.mkv", "/volume*"), "/Media/Shows/x.mkv");
        assert_eq!(super::strip_volume("/volume1/Media/Shows/x.mkv", "/volume1"), "/Media/Shows/x.mkv");
        assert_eq!(super::strip_volume("/srv/x.mkv", "/volume*"), "/srv/x.mkv");
        assert_eq!(super::past_end(600.0), "That's past the end: there's only 10 minutes left.");
        assert_eq!(super::past_end(30.0), "That's past the end: it's nearly over.");
    }
    #[test]
    fn show_names_lose_their_release_tags() {
        assert_eq!(
            super::clean_show("Cyberpunk - Edgerunners - S01 - DUAL 1080p WEB H.264 -NanDesuKa (NF)"),
            "Cyberpunk - Edgerunners"
        );
        assert_eq!(super::clean_show("Cowboy Bebop"), "Cowboy Bebop");
        assert_eq!(super::clean_show("Foundation (2021)"), "Foundation (2021)");
        assert_eq!(super::clean_show("Frieren - Beyond Journey's End"), "Frieren - Beyond Journey's End");
        assert_eq!(super::clean_show("Arcane S01 1080p"), "Arcane");
        assert_eq!(super::clean_show("[Group] Show"), "[Group] Show");
    }
    #[test]
    fn the_page_plays_8_bit_h264_vp9_and_av1_and_mpv_the_rest() {
        let file = |codec: &str, pix: &str, profile: &str| {
            serde_json::json!({
            "streams": [
                {"codec_type": "video", "codec_name": codec, "pix_fmt": pix, "profile": profile, "width": 1920, "height": 800},
                {"codec_type": "audio", "codec_name": "opus", "tags": {"language": "jpn"}, "disposition": {"default": 1}},
                {"codec_type": "audio", "codec_name": "ac3", "tags": {"language": "eng"}, "disposition": {"default": 0}}],
            "format": {"duration": "1440.5"}})
        };
        let p = super::judge(&file("h264", "yuv420p", "High"));
        assert_eq!(p.not_page, None);
        assert_eq!(p.audio, 1, "English over the default track");
        assert_eq!(p.dur, 1440.5);
        assert!((p.aspect - 2.4).abs() < 0.01);
        assert_eq!(super::judge(&file("av1", "yuv420p", "Main")).not_page, None);
        assert!(super::judge(&file("hevc", "yuv420p", "Main")).not_page.is_some());
        assert!(super::judge(&file("h264", "yuv420p10le", "High 10")).not_page.is_some());
        assert!(super::judge(&file("vp9", "yuv420p10le", "Profile 2")).not_page.is_some());
    }
    use super::*;

    fn lib() -> (Vec<String>, Vec<String>) {
        let dirs = vec!["/volume1/Media/Shows".to_string()];
        let files = [
            "Cowboy Bebop/Season 1/Cowboy.Bebop.S01E02-Stray.Dog.Strut.mkv",
            "Cowboy Bebop/Season 1/Cowboy.Bebop.S01E01-Asteroid.Blues.mkv",
            "Cowboy Bebop/Season 1/@eaDir/x.mkv",
            "Firefly/Firefly 1x01 Serenity.mp4",
            "Firefly/Firefly 1x02 The Train Job.mp4",
            "Fallout/Season 2/Fallout.S02E03.mkv",
            "Fallout/Season 1/Fallout.S01E01.mkv",
        ];
        (dirs, files.iter().map(|f| format!("/volume1/Media/Shows/{f}")).filter(|f| is_video(f)).collect())
    }

    #[test]
    fn reads_episode_numbers() {
        assert_eq!(episode("Cowboy.Bebop.S01E02-Stray.mkv"), Some((1, 2)));
        assert_eq!(episode("Firefly 1x02 The Train Job.mp4"), Some((1, 2)));
        assert_eq!(episode("Foundation (2021) - s2e10.mkv"), Some((2, 10)));
        assert_eq!(episode("Chernobyl.1080p.x265.mkv"), None);
    }

    #[test]
    fn understands_requests() {
        assert_eq!(wanted("play season two episode three of Firefly"), (Some(2), Some(3), vec!["firefly".to_string()]));
        assert_eq!(
            wanted("watch cowboy bebop s1e2"),
            (Some(1), Some(2), vec!["cowboy".to_string(), "bebop".to_string()])
        );
    }

    #[test]
    fn picks_show_and_episode() {
        let (dirs, files) = lib();
        let none = |_: &str| None;
        let p = pick(&dirs, &files, "cowboy bebop", none, |f| f.to_string()).unwrap();
        assert_eq!(p.show, "Cowboy Bebop");
        assert_eq!(p.files.len(), 2);
        assert!(p.files[0].contains("S01E01"));
        assert_eq!(p.start, 0);
        let p = pick(&dirs, &files, "firefly episode 2", none, |f| f.to_string()).unwrap();
        assert!(p.files[p.start].contains("Train Job"));
        let p = pick(&dirs, &files, "fallout season 2", none, |f| f.to_string()).unwrap();
        assert!(p.files[p.start].contains("S02E03"));
        assert!(pick(&dirs, &files, "the office", none, |f| f.to_string()).is_none());
    }

    #[test]
    fn resumes_the_last_episode() {
        let (dirs, files) = lib();
        let last = |show: &str| {
            (show == "Cowboy Bebop").then(|| {
                "sftp://nas/Media/Shows/Cowboy Bebop/Season 1/Cowboy.Bebop.S01E02-Stray.Dog.Strut.mkv".to_string()
            })
        };
        let url = |f: &str| format!("sftp://nas{}", f.strip_prefix("/volume1").unwrap());
        let p = pick(&dirs, &files, "play cowboy bebop", last, url).unwrap();
        assert_eq!(p.start, 1);
    }

    #[test]
    fn speaks_episodes() {
        assert_eq!(
            spoken_episode("Cowboy Bebop", "sftp://x/Cowboy.Bebop.S01E05.mkv"),
            "Cowboy Bebop, season 1 episode 5"
        );
    }
}
