//! glassd: the mirror's local daemon. Owns the mic and speaker, runs (or
//! follows) the voice assistant, and feeds the swarm page live state and
//! audio over a WebSocket. All visuals live in the page, served from disk.

#![recursion_limit = "256"] // the tool specs are one big json! literal

mod abilities;
mod agenda;
mod agent;
mod announce;
mod art;
mod audio;
mod auth;
mod button;
mod cast;
mod center;
mod changelog;
mod clock;
mod config;
mod debugfeed;
#[cfg(feature = "eats")]
mod eats;
mod eval;
// the household's own plugins, from household/glassd/ when it's there (build.rs)
#[cfg(household)]
#[path = "../../household/glassd/mod.rs"]
mod household;
mod gabbie;
mod gallery;
mod health;
mod hermes;
mod holiday;
mod hub;
mod icons;
mod lemonade;
mod mcp;
mod memory;
mod mqtt;
mod net;
mod news;
mod notify;
mod picture;
mod plugin;
mod plugins;
mod pop;
mod presence;
#[cfg(feature = "pulse")]
mod pulse;
#[cfg(feature = "prometheus")]
mod readouts;
mod relay;
mod scenes;
mod screen;
mod server;
mod settings;
#[cfg(feature = "sonos")]
mod sonos;
#[cfg(feature = "things")]
mod things;
mod timers;
mod turnlog;
mod uploads;
mod video;
mod vision;
mod voice;
mod vocabulary;
mod volume;
mod wakeword;
mod weather;
mod web;
mod widgets;
mod wiki;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tokio::sync::mpsc;

use crate::config::{Brain, Config};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "glassd=info".into()))
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let selftest = args.iter().any(|a| a == "--selftest");
    // `glassd [config.toml] token add|remove|list ...` manages API callers and exits
    // `glassd [config.toml] token ...` manages API callers; `glassd [config.toml] eval ...`
    // checks the regression cases. Both exit when done.
    // `glassd [config.toml] wake-score model.onnx a.wav b.wav ...` prints each clip's peak score.
    let sub = args.iter().position(|a| a == "token" || a == "eval" || a == "wake-score");
    let cfg_arg = args[..sub.unwrap_or(args.len())].iter().find(|a| !a.starts_with("--"));
    let cfg = Config::load(cfg_arg.map(String::as_str))?;
    if let Some(i) = sub {
        plugin::install(plugin::Registry::new(&cfg, None));
        return match args[i].as_str() {
            "token" => auth::command(&cfg.api.tokens_file, &args[i + 1..]),
            "wake-score" => wakeword::score_command(&cfg.wake.model_dir, &args[i + 1..]),
            _ => eval::command(cfg, &args[i + 1..]).await,
        };
    }
    if selftest {
        return lemonade::selftest(cfg.lemonade).await;
    }
    // Hermes on this Pi: handoffs answer through the reply queue; its jobs survive restarts. Made
    // before anything else because its plugin is one of the mirror's, and the plugins are
    // installed before the first message goes to the page (hub.send asks them).
    let replies = mqtt::Replies::new(cfg.notify.inbox_file.as_ref().map(|p| p.with_file_name("relay-replies.json")));
    let hermes_history = cfg
        .notify
        .inbox_file
        .as_ref()
        .map(|p| p.with_file_name("hermes-history.json"))
        .unwrap_or_else(|| "hermes-history.json".into());
    let hermes = hermes::Hermes::new(cfg.hermes.clone(), replies.clone(), Some(hermes_history));
    plugin::install(plugin::Registry::new(&cfg, Some(hermes.clone())));

    let mut hub = hub::Hub::new();
    hub.vocabulary = vocabulary::Vocabulary::load(cfg.scenes_file.with_file_name("speech-corrections.json"))?;
    hub.scenes = scenes::Scenes::load(cfg.scenes_file.clone());
    hub.quiet_hours =
        settings::QuietHours::load(cfg.scenes_file.with_file_name("quiet-hours.txt"), cfg.notify.quiet_hours.clone());
    if cfg.brain == Brain::Native && cfg.screen.presence_wake && hub.quiet_hours.active() {
        hub.state("off");
    }
    pop::init(hub.clone());
    web::init(&cfg.web, &cfg.video, hub.clone());

    // Notes from other agents: the inbox lives here; the native brain chimes and speaks them.
    let (note_tx, note_rx) = mpsc::unbounded_channel();
    let auth = auth::Auth::load(&cfg.api.owner_token_file, &cfg.api.tokens_file, cfg.api.trust_localhost);
    let mut notes = notify::Notifier::new(hub.clone(), cfg.notify.inbox_file.clone());
    notes.deliver_to(note_tx);
    tokio::spawn({
        let notes = notes.clone();
        async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
            loop {
                tick.tick().await;
                notes.expire();
            }
        }
    });

    let widgets = widgets::Widgets::new(
        hub.clone(),
        cfg.notify
            .inbox_file
            .as_ref()
            .map(|p| p.with_file_name("widgets.json"))
            .unwrap_or_else(|| "widgets.json".into()),
    );
    widgets.set_configured_rotations(cfg.widget_rotations.clone());
    notes.use_uploads(widgets.uploads().clone());
    tokio::spawn({
        let widgets = widgets.clone();
        async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
            loop {
                tick.tick().await;
                widgets.expire();
            }
        }
    });

    tokio::spawn(weather::run_pinned(cfg.weather.clone(), hub.clone(), widgets.clone()));
    tokio::spawn(health::run(widgets.clone()));
    tokio::spawn(weather::run_sky(cfg.weather.clone(), hub.clone()));
    tokio::spawn(agenda::run(cfg.agenda.clone(), hub.clone()));
    tokio::spawn(net::run(
        {
            let mut n = cfg.network.clone();
            if n.reach.is_empty() {
                // the model server, and the MQTT broker
                let model = cfg
                    .lemonade
                    .base_url
                    .split("://")
                    .nth(1)
                    .and_then(|r| r.split('/').next())
                    .unwrap_or_default()
                    .to_string();
                n.reach = [
                    model,
                    if cfg.mqtt.enabled { format!("{}:{}", cfg.mqtt.broker, cfg.mqtt.port) } else { String::new() },
                ]
                .into_iter()
                .filter(|t| t.contains(':'))
                .collect();
            }
            n
        },
        hub.clone(),
    ));
    tokio::spawn(screen::run(cfg.screen.clone(), hub.clone()));
    tokio::spawn(volume::run(cfg.volume.clone(), hub.quiet_hours.clone()));
    let art = art::Art::new(&cfg.art);
    // the plugins' own pollers and stores: the to-dos, the speakers, headlines, dashboards
    plugin::registry().start(&plugin::Host { cfg: cfg.clone(), widgets: widgets.clone(), art: art.clone() });
    video::init(&cfg.video, hub.clone());
    video::set_widgets(widgets.clone());
    // AirPlay: a listener that advertises the mirror as a receiver, and the senders that put a
    // picture or a song on it (see ../CAST.md). Off unless the household asks for it.
    cast::init(&cfg.cast, &cfg.display, hub.clone(), notes.clone());

    // retire any agent-activity trend left in the widget store by an older release
    widgets.delete("axon", "activity");
    // notes and sender widgets over MQTT, for every brain
    if cfg.mqtt.enabled {
        tokio::spawn(mqtt::run(cfg.mqtt.clone(), notes.clone(), widgets.clone(), auth.clone()));
    }

    // Move old relay notes into conversational context; leave ordinary notes alone.
    for note in notes.active() {
        if let Some(id) = note.key.as_deref().and_then(|k| k.strip_prefix("relay:")) {
            replies.push(mqtt::RelayReply {
                id: id.into(),
                from: note.from.clone(),
                text: note.body.clone(),
                request: String::new(),
                error: note.title.contains("problem"),
                announce: false,
            });
            notes.dismiss(&note.id.to_string());
        }
    }
    hermes.start(widgets.clone());

    // The page comes up first; audio can stall on a mic permission prompt or a busy device.
    let (ctl_tx, ctl_rx) = mpsc::channel(8);
    let ctl = (cfg.brain == Brain::Native).then_some(ctl_tx.clone());
    let server = tokio::spawn({
        let (art, widgets) = (art.clone(), widgets.clone());
        let (listen, root, hub, notes, auth) =
            (cfg.listen.clone(), cfg.web_root.clone(), hub.clone(), notes.clone(), auth.clone());
        async move { server::serve(&listen, root, hub, ctl, notes, widgets, auth, art).await }
    });

    let (vad_tx, vad_rx) = std::sync::mpsc::channel();
    let (input, output, channel) = (cfg.input_device.clone(), cfg.output_device.clone(), cfg.input_channel);
    let opening =
        tokio::task::spawn_blocking(move || audio::Audio::start(input.as_deref(), output.as_deref(), channel, vad_tx));
    let slow = tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        tracing::warn!(
            "still waiting for audio devices (on macOS, approve microphone access for the app running glassd)"
        );
    });
    let audio = match opening.await? {
        Ok(a) => {
            a.spawn_features(hub.clone());
            Some(a)
        }
        Err(e) => {
            tracing::warn!("audio unavailable, running display-only: {e:#}");
            None
        }
    };
    slow.abort();

    match (cfg.brain, audio) {
        (Brain::Native, Some(audio)) => {
            let reset = Arc::new(AtomicBool::new(false));
            let (utt_tx, utt_rx) = mpsc::unbounded_channel();
            let (barge_tx, barge_rx) = tokio::sync::watch::channel(0u64);
            let barge_tx = Arc::new(barge_tx);
            let wake: Option<(wakeword::Detector, Vec<f32>, Option<wakeword::Tap>)> = if cfg.wake.enabled() {
                match wakeword::Detector::new(&cfg.wake.model_dir, &cfg.wake.models) {
                    Ok(d) => {
                        let thresholds: Vec<f32> = d.names().iter().map(|n| cfg.wake.threshold_for(n)).collect();
                        tracing::info!("wake word models: {:?} (thresholds {thresholds:?})", d.names());
                        let tap = (!cfg.wake.save_clips.trim().is_empty())
                            .then(|| wakeword::Tap::new(cfg.wake.save_clips.clone().into(), d.names().len()));
                        Some((d, thresholds, tap))
                    }
                    Err(e) => {
                        tracing::warn!(
                            "wake word models unavailable, listening for wake_words in transcripts instead: {e:#}"
                        );
                        None
                    }
                }
            } else {
                None
            };
            let wake_loaded = wake.is_some();
            voice::spawn_vad(vad_rx, reset.clone(), utt_tx, audio.clone(), barge_tx.clone(), wake);
            button::spawn(cfg.button.clone(), cfg.screen.clone(), hub.clone(), ctl_tx, barge_tx, audio.clone());
            let (mut cfg, hub) = (cfg.clone(), hub.clone());
            if !wake_loaded {
                cfg.wake.models.clear(); // no detector: fall back to wake words in transcripts
            }
            tokio::spawn(async move {
                if let Err(e) = voice::run(
                    cfg, hub, audio, reset, utt_rx, ctl_rx, barge_rx, notes, widgets, note_rx, replies, hermes, art,
                )
                .await
                {
                    tracing::error!("native brain stopped: {e:#}");
                }
            });
        }
        (Brain::Native, None) => tracing::warn!("native brain needs audio; display-only"),
        (Brain::Gabbie, _) => {
            tokio::spawn(gabbie::run(cfg.gabbie.event_bus.clone(), hub.clone()));
        }
        (Brain::None, _) => {}
    }

    server.await?
}
