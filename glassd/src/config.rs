use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Which process does the thinking. `native` runs glassd's own
/// VAD -> STT -> LLM -> TTS loop against Lemonade; `gabbie` leaves the mic,
/// speaker and conversation to a running Gabbie and only mirrors its state
/// onto the swarm; `none` serves the page and live audio levels only.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Brain {
    Native,
    Gabbie,
    None,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Address the page, WebSocket and command API are served on.
    pub listen: String,
    /// Directory holding pixels.html; defaults to the repo root next to this crate.
    pub web_root: PathBuf,
    pub brain: Brain,
    /// Substring match on the device name; unset uses the system default.
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    /// Listen to one channel of a multi-channel mic (0 is the first) instead of their mix: on the
    /// reSpeaker XVF3800, channel 1 is its own echo-cancelled output. Unset mixes them all.
    pub input_channel: Option<usize>,
    /// Said at the start of a request when not already awake. Matched as whole
    /// words, so list the ways Whisper tends to mishear it too.
    pub wake_words: Vec<String>,
    /// Household names to bias toward during a voice turn.
    pub speech_hints: Vec<String>,
    /// How long after a reply follow-ups are accepted without the wake word.
    pub awake_seconds: f32,
    /// The conversation so far survives a restart if its last exchange was this recent (0: never).
    pub history_minutes: f32,
    /// Let her hear you while she talks (through echo cancellation) and stop when you
    /// talk over her. Off: the mic is muted while she speaks.
    pub barge_in: bool,
    /// Minutes of quiet in ambient before the screen goes off; 0 = never.
    pub ambient_minutes: f32,
    /// Fast-path commands handled without the LLM; re-read on every utterance.
    pub rules_file: Option<PathBuf>,
    /// Voice-command examples for display hints and her own answers.
    pub abilities_file: Option<PathBuf>,
    /// Now and then on the resting clock, a quiet "try saying..." line.
    pub ambient_tips: bool,
    /// Long-term memory (Markdown, one `- ` fact per line); read every turn, written by her tools.
    pub memory_file: Option<PathBuf>,
    /// Where the per-turn log goes (turns-YYYY-MM-DD.jsonl); unset = no turn log.
    pub log_dir: Option<PathBuf>,
    /// Days of turn log to keep; 0 = all.
    pub log_keep_days: u32,
    pub lemonade: Lemonade,
    pub gabbie: Gabbie,
    pub weather: Weather,
    pub mqtt: Mqtt,
    /// Agents she can message by name (each goes through Hermes), with the other names they get
    /// called or Whisper mishears: `hermes = ["hermys"]`, `claude = []`.
    pub agents: std::collections::HashMap<String, Vec<String>>,
    pub notify: Notify,
    pub api: Api,
    pub agenda: Agenda,
    pub sonos: Sonos,
    pub video: Video,
    pub prometheus: Prometheus,
    pub things: Things,
    pub pulse: Pulse,
    pub button: Button,
    pub screen: Screen,
    pub display: Display,
    pub cast: Cast,
    pub volume: Volume,
    pub holiday: Holiday,
    pub network: Network,
    pub wake: Wake,
    pub art: Art,
    pub web: Web,
    pub news: News,
    pub widget_rotations: Vec<WidgetRotation>,
    pub scenes_file: PathBuf,
    pub eats: Eats,
    /// Hermes on this Pi, the agent she hands questions and errands to (see hermes.rs).
    pub hermes: crate::hermes::Config,
    /// Settings for plugins that aren't part of this repo (a household's own, from household/):
    /// `[plugin.<name>]` tables, each read by its plugin (`Config::plugin_path`).
    pub plugin: std::collections::BTreeMap<String, toml::Table>,
    /// The config file's directory, which relative paths are resolved against.
    #[serde(skip)]
    pub base: PathBuf,
    /// Which plugins run (plugin.rs): built-ins to leave out, and tools from other processes.
    pub plugins: Plugins,
}

/// Geekpad Eats, the meal planner and King Soopers cart (eats.rs). Here rather than there so a
/// build without the eats plugin still reads a config that has the section.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Eats {
    pub base_url: String,
    pub token_file: Option<PathBuf>,
}

/// Plugins (plugin.rs). Built-ins come with the build (cargo features); this turns them off for one
/// mirror, and adds MCP servers whose tools she can use like her own.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Plugins {
    /// Plugin names to leave out even though this build has them: `["eats", "sonos"]`. Fewer tools
    /// is a sharper small model, so leave out what this household doesn't use.
    pub disabled: Vec<String>,
    /// Tools from other processes over the Model Context Protocol (mcp.rs).
    pub mcp: Vec<McpServer>,
}

/// One MCP server: a command glassd starts (stdio) or an address it posts to (streamable HTTP).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct McpServer {
    /// The plugin's name: in logs, `[plugins] disabled` and abilities.toml's `plugin = ...`.
    pub name: String,
    /// Program and arguments, started by glassd and spoken to over stdin/stdout.
    pub command: Vec<String>,
    /// Environment for `command`, on top of glassd's own.
    pub env: std::collections::BTreeMap<String, String>,
    /// Or: a streamable-HTTP MCP endpoint (`http://host:port/mcp`).
    pub url: String,
    /// A bearer token for `url`, on the file's first line. A secret: kept out of git.
    pub token_file: Option<PathBuf>,
    /// Only these of its tools are offered (unset: all of them). Every tool is one more thing a
    /// small model has to choose between, so offer what she needs.
    pub tools: Vec<String>,
    /// Which calls are plain actions, answered with a chirp: tool = true (always), or a list of
    /// the `action` values that are (`lights = ["on", "off"]`). Anything else is spoken.
    pub quiet: std::collections::BTreeMap<String, McpQuiet>,
    /// Tools that look something up, so the round after them is heard.
    pub lookup: Vec<String>,
    /// A paragraph for her tool rules: when to use these tools and when not.
    pub prompt: String,
    /// Words that mean he asked for something these tools do (the unacted-command nudge).
    pub action_hints: Vec<String>,
    /// Seconds a call may take before she gives up on it.
    pub timeout_seconds: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum McpQuiet {
    Always(bool),
    Actions(Vec<String>),
}

/// An ordered cycle of widgets sharing one named corner.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct WidgetRotation {
    pub slot: String,
    pub widgets: Vec<String>,
    #[serde(default = "rotation_interval")]
    pub seconds: u64,
}

fn rotation_interval() -> u64 {
    30
}

/// Headlines from the saved pages' RSS/Atom feeds (news.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct News {
    pub enabled: bool,
    pub poll_minutes: u64,
    /// A Headlines list on the glass, the newest couple from each source.
    pub widget: bool,
    /// Which saved pages' feeds the widget mixes; [] = all of them.
    pub widget_sources: Vec<String>,
    /// Seconds each story stays on the shelf before the next.
    pub rotate_seconds: u64,
}

impl Default for News {
    fn default() -> Self {
        Self { enabled: true, poll_minutes: 15, widget: true, widget_sources: Vec::new(), rotate_seconds: 30 }
    }
}

/// Web pages on the glass (web.rs): favorites by name, and which hosts other pages may come from.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Web {
    /// Named pages ([[page]] name, aliases, url, zoom), re-read on every request.
    pub favorites_file: PathBuf,
    /// Hosts a page that isn't a favorite may come from (a favorite's own host always may).
    pub allow_hosts: Vec<String>,
    /// Any http(s) address may be shown, not just favorites and allow_hosts ("show me the Times").
    pub any_site: bool,
    /// The browser for full-screen pages: a separate kiosk window over the mirror's page, for sites
    /// that won't be framed or when full screen is asked for. "" turns full-screen pages off.
    pub browser: String,
    /// Its DevTools port on localhost, so she can read the page and scroll it.
    pub debug_port: u16,
    /// A full-screen page closes itself after this long; 0 = only when asked (or the mirror sleeps).
    pub window_minutes: u64,
    /// How much bigger the window draws a page than its normal size, for reading across the room;
    /// a favorite's zoom overrides it.
    pub window_zoom: f64,
}

impl Default for Web {
    fn default() -> Self {
        Self {
            favorites_file: "web.toml".into(),
            allow_hosts: Vec::new(),
            any_site: false,
            browser: "chromium".into(),
            debug_port: 9223,
            window_minutes: 15,
            window_zoom: 1.25,
        }
    }
}

/// Pictures glassd may fetch, re-encode and serve to the page (art.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Art {
    /// Hosts pictures may come from: an entry allows itself and its subdomains, or a host:port.
    pub allow_hosts: Vec<String>,
}

/// On-device wake word (wakeword.rs). With no models, every utterance is transcribed and
/// checked for `wake_words` instead.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Wake {
    /// openWakeWord models (.onnx), one per name; any of them wakes her.
    pub models: Vec<PathBuf>,
    /// Holds melspectrogram.onnx and embedding_model.onnx.
    pub model_dir: PathBuf,
    /// Score (0-1) that counts as hearing her name; higher = fewer false wakes, more misses.
    pub threshold: f32,
    /// Per name (the model file's stem, e.g. `kagami = 0.6`), overriding `threshold`.
    pub thresholds: std::collections::HashMap<String, f32>,
    /// A soft blip the moment her name is heard (not in quiet hours).
    pub chime: bool,
    /// Where near misses and wakes are saved as short WAVs to retrain from; "" saves nothing.
    pub save_clips: String,
}

impl Default for Wake {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            model_dir: "wake".into(),
            threshold: 0.5,
            thresholds: Default::default(),
            chime: true,
            save_clips: String::new(),
        }
    }
}

impl Wake {
    pub fn enabled(&self) -> bool {
        !self.models.is_empty()
    }

    pub fn threshold_for(&self, name: &str) -> f32 {
        self.thresholds.get(name).copied().unwrap_or(self.threshold)
    }
}

/// The swarm's holiday looks (holiday.rs).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Holiday {
    pub birthdays: Vec<Birthday>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Birthday {
    /// Written on the glass.
    pub name: String,
    /// "MM-DD"
    pub date: String,
}

/// Her speaking volume by time of day (volume.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Volume {
    /// Sets the speaker's level; `{}` becomes a percentage. "" leaves the volume alone.
    pub command: String,
    pub day: u32,
    pub night: u32,
    /// Local "HH:MM-HH:MM"; "" uses [notify] quiet_hours.
    pub night_hours: String,
}

impl Default for Volume {
    fn default() -> Self {
        Self { command: String::new(), day: 50, night: 25, night_hours: String::new() }
    }
}

/// Watching the network (net.rs): a widget on the glass only while something's wrong.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Network {
    pub enabled: bool,
    /// The interface the mirror should be on ("eth0"): being on anything else shows. "" = any.
    pub expect: String,
    /// Wi-Fi weaker than this (dBm) shows, when Wi-Fi is what it's on.
    pub weak_dbm: i32,
    /// host:port of servers she needs; each gets a TCP connect per check. Empty: the model
    /// server and the MQTT broker from their own sections.
    pub reach: Vec<String>,
}

impl Default for Network {
    fn default() -> Self {
        Self { enabled: true, expect: String::new(), weak_dbm: -72, reach: Vec::new() }
    }
}

/// Notes other agents send the mirror (POST /api/notify, MQTT axon/notify/<source>).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Notify {
    /// Where the inbox is kept so notes survive a restart; unset = memory only.
    pub inbox_file: Option<PathBuf>,
    /// Local "HH:MM-HH:MM" when urgent notes only chime (unless marked critical); "" = never.
    pub quiet_hours: String,
}

/// Today's calendar for the agenda widget (see agenda.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Agenda {
    /// A private file holding the calendar's ICS link (it's a secret: anyone with it can read
    /// the calendar). Missing or empty: no agenda.
    pub url_file: PathBuf,
    pub refresh_minutes: u64,
    /// How many calendar days ahead the widget reaches, today included (clamped to 1..=14).
    /// More than 1 keeps the shelf busy after today's events run out.
    pub days: u32,
    /// The household's zone, named the way the tz database names it. It's what a calendar's
    /// zoneless date or time means (an all-day holiday, Outlook's "Mountain Standard Time") and
    /// where today starts; a machine set to another zone doesn't change it.
    pub timezone: String,
}

impl Default for Agenda {
    fn default() -> Self {
        Self { url_file: "calendar.url".into(), refresh_minutes: 10, days: 2, timezone: "America/New_York".into() }
    }
}

/// The house's Sonos speakers, for the now-playing widget and music by voice (see sonos.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Sonos {
    pub enabled: bool,
    /// The room the mirror is in: its music is shown first and is what "pause" means.
    pub room: String,
    /// The favorite a bare "start the music" plays; "" takes the first playlist favorite.
    pub favorite: String,
    /// Speaker addresses, when SSDP discovery can't reach them; empty = discover.
    pub speakers: Vec<String>,
    pub poll_seconds: u64,
}

impl Default for Sonos {
    fn default() -> Self {
        Self { enabled: true, room: String::new(), favorite: String::new(), speakers: Vec::new(), poll_seconds: 5 }
    }
}

/// Video on the screen with mpv: library shows from the NAS and YouTube (see video.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Video {
    pub enabled: bool,
    pub mpv: String,
    /// mpv's JSON IPC socket.
    pub socket: PathBuf,
    /// yt-dlp for mpv's YouTube hook; "" = whatever mpv finds on PATH.
    pub ytdl_path: String,
    pub youtube_format: String,
    /// Who lists the library (`ssh <host> find <dirs>`); "" = the dirs are local paths.
    pub library_host: String,
    /// Folders holding one folder per show.
    pub library_dirs: Vec<String>,
    /// Prepended to a file's path for mpv (e.g. sftp://user@nas); "" = play the path as is.
    pub url_base: String,
    /// Taken off the front of a path before url_base goes on (the NAS's /volume1).
    pub strip_prefix: String,
    /// The episode last played, per show.
    pub progress_file: PathBuf,
    /// mpv's resume positions.
    pub watch_later_dir: PathBuf,
    /// mpv's output, for when a video won't start.
    pub log_file: PathBuf,
    /// Starting volume, 0-100.
    pub volume: f64,
    /// The volume while she listens and talks.
    pub duck_volume: f64,
    pub extra_args: Vec<String>,
    /// Shell commands run before mpv starts and after it exits (and when glassd starts, in case it
    /// went while mpv was up): on the mirror, turning the panel for whatever covers full screen and
    /// can't turn itself — mpv's window (which can't turn its own subtitles) and the full-screen
    /// web window (whose site turns itself for a monitor, never for a portrait glass) — and back
    /// for the page, which turns itself.
    pub mpv_before: String,
    pub mpv_after: String,
    /// Play in the page's <video> (inside the swarm) when the browser can decode the file (H.264,
    /// VP9, AV1, 8-bit); everything else, and YouTube, falls back to mpv. false = always mpv.
    pub page: bool,
    /// Probes a file's codecs, and repackages it for the page (video copied, audio to AAC).
    pub ffprobe: String,
    pub ffmpeg: String,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            enabled: false,
            mpv: "mpv".into(),
            socket: "/tmp/glass-mpv.sock".into(),
            ytdl_path: String::new(),
            youtube_format: "bestvideo[height<=?1080][vcodec^=avc1]+bestaudio/best[height<=?1080]".into(),
            library_host: String::new(),
            library_dirs: Vec::new(),
            url_base: String::new(),
            strip_prefix: String::new(),
            progress_file: "video-progress.json".into(),
            watch_later_dir: "video-positions".into(),
            log_file: "logs/mpv.log".into(),
            volume: 70.0,
            duck_volume: 20.0,
            extra_args: Vec::new(),
            mpv_before: String::new(),
            mpv_after: String::new(),
            page: true,
            ffprobe: "ffprobe".into(),
            ffmpeg: "ffmpeg".into(),
        }
    }
}

/// The push button under the mirror (see button.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Button {
    /// GPIO line the button pulls to ground; unset = no button.
    pub line: Option<u32>,
    /// gpiochip holding that line (`gpiodetect`); gpiochip0 is the header on a Pi 5.
    pub chip: String,
}

impl Default for Button {
    fn default() -> Self {
        Self { line: None, chip: "gpiochip0".into() }
    }
}

/// Powering the physical screen down while she's off (see screen.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Screen {
    /// Shell command that powers the screen down; "" leaves the screen alone.
    pub off_command: String,
    pub on_command: String,
    /// Seconds in "off" before powering down, so the page fades out first.
    pub off_delay_seconds: f32,
    /// Use fresh camera reports to wake outside [notify] quiet_hours.
    pub presence_wake: bool,
    /// Seconds of confirmed vacancy before returning to off.
    pub presence_sleep_seconds: u64,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            off_command: String::new(),
            on_command: String::new(),
            off_delay_seconds: 3.0,
            presence_wake: false,
            presence_sleep_seconds: 45,
        }
    }
}

/// Which way the glass is up — the one place that's written down. The mirror is a portrait picture
/// on a landscape panel: the page turns itself (`page/turned.html`), and a cover that can't turn
/// itself — mpv's window, a full-screen web window, a mirrored phone — gets the panel turned
/// instead, which is the same fact spelled the other way round. Spelling it twice is how a cover
/// ends up upside down, so `[video] mpv_before`/`mpv_after` are derived from this unless they're
/// set by hand.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Display {
    /// Degrees the page is turned from the panel, as `page/turned.html` takes it: -90 on the mirror.
    pub turn: i16,
    /// The panel's connector, for the covers that need it turned (`wlr-randr --output <this>`);
    /// "" never turns the panel, which is right for a machine with no mirror on it.
    pub output: String,
}

impl Default for Display {
    fn default() -> Self {
        Self { turn: -90, output: String::new() }
    }
}

impl Display {
    /// How far the panel is turned so a cover drawn straight into it reads the way the turned page
    /// does: the opposite of the page's own turn, or `normal` when the page isn't turned at all.
    /// `None` = never turn the panel (no connector named, or a turn that isn't a quarter turn).
    pub fn panel_transform(&self) -> Option<u16> {
        if self.output.trim().is_empty() {
            return None;
        }
        match self.turn.rem_euclid(90) {
            0 => Some((-self.turn.rem_euclid(360)).rem_euclid(360) as u16),
            _ => {
                tracing::warn!("display: turn {} is not a quarter turn; covers will be sideways", self.turn);
                None
            }
        }
    }

    /// The commands `[video] mpv_before`/`mpv_after` fall back to: turn the panel for a cover, and
    /// hand it back to the page, which turns itself.
    pub fn cover_commands(&self) -> (String, String) {
        match self.panel_transform() {
            None => (String::new(), String::new()),
            Some(0) => (String::new(), format!("wlr-randr --output {} --transform normal", self.output)),
            Some(deg) => (
                format!("wlr-randr --output {} --transform {deg}", self.output),
                format!("wlr-randr --output {} --transform normal", self.output),
            ),
        }
    }
}

/// Who may put something on the glass, and what it costs them.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CastAccess {
    /// Only devices that have typed the code shown on the glass, once each.
    Paired,
    /// Anyone on the network the mirror is on. A living room with a family LAN, said out loud.
    Anyone,
}

/// Casting to the glass (see ../CAST.md). Off by default: a mirror that doesn't ask for this
/// advertises nothing, so nobody can find it to cast at.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Cast {
    pub enabled: bool,
    /// What senders see in their picker.
    pub name: String,
    pub access: CastAccess,
    /// A sender may wake a dark glass.
    pub wake_screen: bool,
    /// Whether a cast is allowed while [notify] quiet_hours run. Allowed by default: whoever
    /// switched casting on owns the night, and refusing by default turned the feature off at
    /// exactly the hours it gets asked for. Set false for a mirror that must stay silent — a cast
    /// is then refused outright, since a stream's own level is the sender's to turn down and
    /// "play it quietly" is not something this mirror can promise.
    pub quiet_hours: bool,
    /// End a session nobody has touched. 0 = never.
    pub max_minutes: u32,
    /// Where the paired devices live (airplay's own register, which is what refuses a stranger).
    pub paired_file: PathBuf,
    /// airplay: a private key kept here, so a device stays paired across restarts.
    pub key_file: PathBuf,
    /// airplay's own output, for when a phone says no and nothing else says why.
    pub log_file: PathBuf,
    pub airplay: CastAirplay,
}

impl Default for Cast {
    fn default() -> Self {
        Self {
            enabled: false,
            name: "Glass".into(),
            access: CastAccess::Paired,
            wake_screen: true,
            quiet_hours: true,
            max_minutes: 180,
            paired_file: "cast-paired.txt".into(),
            key_file: "cast-airplay.key".into(),
            log_file: "logs/cast.log".into(),
            airplay: CastAirplay::default(),
        }
    }
}

/// AirPlay mirroring and audio, by the UxPlay server (GPLv3) as a child process, the way mpv is
/// a child for video: glassd starts it, owns the panel around it and stops it, and carries none of
/// its code. UxPlay has no control socket, so what it can be told is what it's told at start.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CastAirplay {
    pub enabled: bool,
    /// The uxplay binary; "" turns this off on a mirror that hasn't got it.
    pub command: String,
    /// TCP and UDP ports n, n+1, n+2 (mDNS is UDP 5353 besides).
    pub ports: u16,
    /// What to ask the sender for, `wxh[@hz]`. Portrait by default: a cover has the panel turned,
    /// so the glass is 1080 wide by 1920. A household that wants a landscape glass for a fling
    /// names a landscape mode here and turns the panel itself (see [display]).
    pub resolution: String,
    /// Ceiling on the mirrored framerate, and on what the sender is asked for.
    pub fps: u32,
    /// GStreamer pieces, for the machine's sake rather than taste: `waylandsink` under labwc, and
    /// `pipewiresink`/`pulsesink`/`alsasink` beside glassd on the speaker.
    pub videosink: String,
    pub audiosink: String,
    /// "" leaves the picture the way the sender drew it; `R`/`L` turns it a quarter turn for a
    /// sender that ignores the portrait mode asked of it.
    pub rotate: String,
    /// Seconds of silence after which the sender is considered gone. Its own default leaves the
    /// last picture frozen on the glass, which is not something to leave behind.
    pub reset_seconds: u32,
    /// Extra arguments, verbatim, for anything this list hasn't got.
    pub extra_args: Vec<String>,
}

impl Default for CastAirplay {
    fn default() -> Self {
        Self {
            enabled: true,
            command: "uxplay".into(),
            // The AirPlay port and the two beside it. UxPlay's own default base is 7100; this is the
            // convention senders' documentation uses and the one tools/glass-cast.sh --check looks for.
            ports: 7000,
            resolution: "1080x1920@30".into(),
            fps: 30,
            videosink: "waylandsink".into(),
            audiosink: "pipewiresink".into(),
            rotate: String::new(),
            reset_seconds: 15,
            extra_args: Vec::new(),
        }
    }
}

/// Readouts from the homelab's Prometheus (see readouts.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Prometheus {
    /// Its base address; "" turns readouts off.
    pub url: String,
    /// What to show, re-read every poll.
    pub readouts_file: PathBuf,
    pub poll_seconds: u64,
}

impl Default for Prometheus {
    fn default() -> Self {
        Self { url: String::new(), readouts_file: "readouts.toml".into(), poll_seconds: 30 }
    }
}

/// Pulse dashboard readouts (see pulse.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Pulse {
    /// Its base address; "" turns the provider off.
    pub url: String,
    pub poll_seconds: u64,
    /// Which widgets to show: "fleet" (only when a host is unwell), "playing", "thrust".
    pub show: Vec<String>,
}

impl Default for Pulse {
    fn default() -> Self {
        Self { url: String::new(), poll_seconds: 300, show: vec!["fleet".into()] }
    }
}

/// Things 3's Today list, through things.http (see things.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Things {
    /// The service's address; "" turns it off.
    pub url: String,
    /// `user:password` for its HTTP Basic auth, on the first line. A secret: kept out of git.
    pub credentials_file: PathBuf,
    pub poll_seconds: u64,
}

impl Default for Things {
    fn default() -> Self {
        Self { url: String::new(), credentials_file: "things.secret".into(), poll_seconds: 60 }
    }
}

/// Who may use the HTTP API and MQTT inputs (see auth.rs).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Api {
    /// The owner token: every scope, acts as anyone. Made up on first run if missing.
    pub owner_token_file: PathBuf,
    /// Per-caller tokens and scopes, managed with `glassd token add|remove|list`.
    pub tokens_file: PathBuf,
    /// Requests from this machine act as the owner without a token (the kiosk browser, local
    /// hooks). Turn off if glassd ever sits behind a local reverse proxy.
    pub trust_localhost: bool,
}

impl Default for Api {
    fn default() -> Self {
        Self { owner_token_file: "notify.token".into(), tokens_file: "tokens.toml".into(), trust_localhost: true }
    }
}

/// The household MQTT broker the mirror reads notes and sender widgets from.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Mqtt {
    pub enabled: bool,
    pub broker: String,
    pub port: u16,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self { enabled: true, broker: "localhost".into(), port: 1883 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Weather {
    pub place: String,
    pub latitude: f64,
    pub longitude: f64,
    pub fahrenheit: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Self { place: "New York".into(), latitude: 40.7128, longitude: -74.006, fahrenheit: true }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Lemonade {
    /// OpenAI-compatible server for speech (STT/TTS), and for chat unless `chat_url` is set.
    pub base_url: String,
    /// Separate OpenAI-compatible server for chat, e.g. a faster dedicated LLM box.
    pub chat_url: Option<String>,
    /// Chat model id; unset (or not currently loaded) picks the first loaded chat model.
    pub llm_model: Option<String>,
    /// Optional image model on base_url for explicit camera requests.
    pub vision_model: Option<String>,
    /// Default description length, unless the current command asks for another level.
    pub vision_detail: crate::vision::Detail,
    pub stt_model: String,
    pub tts_model: String,
    pub tts_voice: String,
    pub temperature: f32,
    /// Her soul (SOUL.md): re-read at the start of every turn, so the personality can be
    /// edited live, and appended to by her `update_soul` tool. Falls back to `system_prompt`.
    pub system_prompt_file: Option<PathBuf>,
    pub system_prompt: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Gabbie {
    /// Gabbie's JSON-lines event bus (see gabbie/eventbus.py).
    pub event_bus: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:8000".into(),
            web_root: Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
            brain: Brain::Native,
            input_device: None,
            output_device: None,
            input_channel: None,
            wake_words: vec!["mirror".into(), "mira".into()],
            speech_hints: Vec::new(),
            awake_seconds: 20.0,
            history_minutes: 10.0,
            barge_in: true,
            ambient_minutes: 30.0,
            rules_file: None,
            abilities_file: None,
            ambient_tips: true,
            memory_file: None,
            log_dir: None,
            log_keep_days: 30,
            lemonade: Lemonade::default(),
            gabbie: Gabbie::default(),
            weather: Weather::default(),
            mqtt: Mqtt::default(),
            agents: Default::default(),
            notify: Notify::default(),
            api: Api::default(),
            agenda: Agenda::default(),
            sonos: Sonos::default(),
            video: Video::default(),
            prometheus: Prometheus::default(),
            things: Things::default(),
            pulse: Pulse::default(),
            button: Button::default(),
            screen: Screen::default(),
            display: Display::default(),
            cast: Cast::default(),
            volume: Volume::default(),
            holiday: Holiday::default(),
            network: Network::default(),
            wake: Wake::default(),
            art: Art::default(),
            web: Web::default(),
            news: News::default(),
            widget_rotations: Vec::new(),
            scenes_file: "saved-scenes.json".into(),
            eats: Default::default(),
            hermes: Default::default(),
            plugins: Default::default(),
            plugin: Default::default(),
            base: ".".into(),
        }
    }
}

// Defaults match what Gabbie already uses against the same server.
impl Default for Lemonade {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:13305/v1".into(),
            chat_url: None,
            llm_model: None,
            vision_model: None,
            vision_detail: Default::default(),
            stt_model: "Whisper-Tiny".into(),
            tts_model: "kokoro-v1".into(),
            tts_voice: "af_heart".into(),
            // Gabbie measured premature empty replies at the server default of 1.0.
            temperature: 0.6,
            system_prompt_file: None,
            system_prompt: "You are the voice of a smart mirror in Patrick's home, speaking out loud. \
                Never use markdown, lists, or symbols - everything is read aloud exactly as written. \
                Keep replies to one or two short spoken sentences unless asked for detail. \
                Be warm and a little playful."
                .into(),
        }
    }
}

impl Default for Gabbie {
    fn default() -> Self {
        Self { event_bus: "127.0.0.1:8765".into() }
    }
}

/// Settings that moved or went away, with what to do instead.
const RENAMED: [(&str, &str); 2] = [
    ("notify.token_file", "use [api] owner_token_file"),
    ("notify.protect_commands", "every /api route now needs a token; see [api]"),
];

impl Config {
    /// Parses a config, returning it with a warning for each key that does nothing: a typo,
    /// or a setting that moved.
    fn parse(text: &str) -> anyhow::Result<(Self, Vec<String>)> {
        let mut ignored = Vec::new();
        let cfg = serde_ignored::deserialize(toml::Deserializer::parse(text)?, |key| ignored.push(key.to_string()))?;
        let problems = ignored
            .into_iter()
            .map(|key| match RENAMED.iter().find(|(old, _)| *old == key) {
                Some((_, now)) => format!("`{key}` no longer exists; {now}"),
                None => format!("unknown setting `{key}` is ignored (typo?)"),
            })
            .collect();
        Ok((cfg, problems))
    }

    /// Loads `path` if given, else `glassd.toml` in the working directory if it
    /// exists, else built-in defaults.
    pub fn load(path: Option<&str>) -> anyhow::Result<Self> {
        let path = match path {
            Some(p) => PathBuf::from(p),
            None => {
                let p = PathBuf::from("glassd.toml");
                if !p.exists() {
                    return Ok(Self::default());
                }
                p
            }
        };
        let mut text =
            std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("reading {}: {e}", path.display()))?;
        // Relative paths are relative to the config file, not wherever glassd was started.
        let base = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // A household's own settings (hosts, models, where it is) live outside this repo, in
        // household/glassd.toml beside the repo root, laid over this file key by key.
        let household = base.join("../household/glassd.toml");
        if household.exists() {
            let over = std::fs::read_to_string(&household)
                .map_err(|e| anyhow::anyhow!("reading {}: {e}", household.display()))?;
            text = overlay(&text, &over).map_err(|e| anyhow::anyhow!("{}: {e}", household.display()))?;
            tracing::info!("household settings from {}", household.display());
        }
        let (mut cfg, problems) = Self::parse(&text).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
        for p in problems {
            tracing::warn!("{}: {p}", path.display());
        }
        cfg.base = base.to_path_buf();
        if cfg.web_root.is_relative() {
            cfg.web_root = base.join(&cfg.web_root);
        }
        for p in [
            cfg.lemonade.system_prompt_file.as_mut(),
            cfg.rules_file.as_mut(),
            cfg.abilities_file.as_mut(),
            cfg.memory_file.as_mut(),
            cfg.log_dir.as_mut(),
            cfg.notify.inbox_file.as_mut(),
            Some(&mut cfg.api.owner_token_file),
            Some(&mut cfg.api.tokens_file),
            Some(&mut cfg.agenda.url_file),
            Some(&mut cfg.prometheus.readouts_file),
            Some(&mut cfg.web.favorites_file),
            Some(&mut cfg.things.credentials_file),
            Some(&mut cfg.scenes_file),
            Some(&mut cfg.cast.paired_file),
            Some(&mut cfg.cast.key_file),
            Some(&mut cfg.cast.log_file),
            cfg.eats.token_file.as_mut(),
            cfg.hermes.key_file.as_mut(),
            cfg.hermes.instructions_file.as_mut(),
        ]
        .into_iter()
        .chain(cfg.plugins.mcp.iter_mut().map(|m| m.token_file.as_mut()))
        .flatten()
        {
            if p.is_relative() {
                *p = base.join(&*p);
            }
        }
        // Which way the glass is up is written once, in [display] turn. A cover that can't turn
        // itself (mpv, a web window, a sender's picture) gets its commands from there unless the
        // household wrote its own, which is how a machine with no mirror on it turns nothing.
        if cfg.video.mpv_before.trim().is_empty() && cfg.video.mpv_after.trim().is_empty() {
            let (before, after) = cfg.display.cover_commands();
            cfg.video.mpv_before = before;
            cfg.video.mpv_after = after;
        }
        Ok(cfg)
    }
}

impl Config {
    /// A path setting of a plugin outside this repo, `[plugin.<name>] <key> = "..."`, resolved
    /// against the config file's directory like every other path; `default` when it's unset.
    #[cfg_attr(not(household), allow(dead_code))] // for household plugins
    pub fn plugin_path(&self, plugin: &str, key: &str, default: &str) -> PathBuf {
        let p = self.plugin.get(plugin).and_then(|t| t.get(key)).and_then(|v| v.as_str()).unwrap_or(default);
        let p = PathBuf::from(p);
        if p.is_relative() { self.base.join(p) } else { p }
    }
}

/// `over`'s keys laid onto `base`: tables merge key by key, anything else (arrays too) replaces.
fn overlay(base: &str, over: &str) -> anyhow::Result<String> {
    fn merge(into: &mut toml::Table, from: toml::Table) {
        for (k, v) in from {
            match (into.get_mut(&k), v) {
                (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
                (_, v) => {
                    into.insert(k, v);
                }
            }
        }
    }
    let mut table: toml::Table = toml::from_str(base)?;
    merge(&mut table, toml::from_str(over)?);
    Ok(toml::to_string(&table)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn household_settings_lay_over_the_shipped_ones() {
        let text = overlay(
            "wake_words = [\"albedo\"]\n[weather]\nlatitude = 0.0\nlongitude = 0.0\n",
            "wake_words = [\"kagami\"]\n[weather]\nlatitude = 1.5\n[plugin.cards]\nfile = \"c.txt\"\n",
        )
        .unwrap();
        let (cfg, problems) = Config::parse(&text).unwrap();
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(cfg.wake_words, ["kagami"]);
        assert_eq!((cfg.weather.latitude, cfg.weather.longitude), (1.5, 0.0));
        let cfg = Config { base: "/g".into(), ..cfg };
        assert_eq!(cfg.plugin_path("cards", "file", "x"), PathBuf::from("/g/c.txt"));
        assert_eq!(cfg.plugin_path("cards", "other", "x"), PathBuf::from("/g/x"));
    }

    #[test]
    fn unknown_and_moved_keys_are_reported_not_fatal() {
        let (cfg, problems) =
            Config::parse("awake_secnds = 5\n[notify]\nprotect_commands = true\nquiet_hours = \"22:00-06:00\"\n")
                .unwrap();
        assert_eq!(cfg.notify.quiet_hours, "22:00-06:00");
        assert_eq!(
            problems,
            [
                "unknown setting `awake_secnds` is ignored (typo?)",
                "`notify.protect_commands` no longer exists; every /api route now needs a token; see [api]",
            ]
        );
    }

    #[test]
    fn the_shipped_config_has_no_unknown_keys() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/glassd.toml")).unwrap();
        assert_eq!(Config::parse(&text).unwrap().1, Vec::<String>::new());
    }

    /// A household checkout ships its own config beside this tree, and nothing reads it until the
    /// mirror boots, where an unknown key is a section silently missing. Same check, that file
    /// (household.md; only when this build carries a household overlay to check).
    #[cfg(household)]
    #[test]
    fn the_shipped_household_config_has_no_unknown_keys() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../household/glassd.toml"))
            .expect("household/glassd.toml beside the tree");
        assert_eq!(Config::parse(&text).unwrap().1, Vec::<String>::new());
    }

    /// One rotation, written down once. The kiosk opens the page turned -90, so a cover that draws
    /// into the panel has to have the panel turned the other way — and the shipped config must not
    /// say the same thing a second time in `[video]`, which is how the two came to disagree
    /// (../CAST.md, ../AGENTS.md).
    #[test]
    fn the_shipped_config_turns_the_panel_to_match_the_page() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/glassd.toml")).unwrap();
        let cfg = Config::parse(&text).unwrap().0;
        assert_eq!(cfg.display.turn, -90, "what ~/bin/glass-kiosk asks page/turned.html for");
        let (before, after) = cfg.display.cover_commands();
        assert_eq!(before, "wlr-randr --output HDMI-A-1 --transform 90");
        assert_eq!(after, "wlr-randr --output HDMI-A-1 --transform normal");
        // The same argument ships the casting defaults: nobody is advertised to until a household
        // says so, a stranger cannot get a picture on this mirror, and the glass may wake for it.
        assert!(!cfg.cast.enabled, "a mirror opts into being cast to");
        assert_eq!(cfg.cast.access, CastAccess::Paired, "by default, paired devices only");
        assert!(cfg.cast.wake_screen, "casting means putting something on the glass, which means waking it");
        assert!(cfg.cast.quiet_hours, "and the household that turned casting on may cast at night");
        assert!(
            cfg.video.mpv_before.is_empty() && cfg.video.mpv_after.is_empty(),
            "[video] leaves the panel turn to [display]"
        );
        assert!(!cfg.cast.enabled, "a mirror that hasn't asked for casting advertises nothing");
        assert_eq!(cfg.cast.access, CastAccess::Paired, "a stranger's phone needs the code on the glass");
    }
}
