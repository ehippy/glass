//! The house's Sonos speakers (sonos.rs): the `music` tool, the now-playing widget and its cover.

use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Host, Plugin, Quiet, Tool, WidgetName};

pub struct Sonos(pub crate::sonos::Sonos);

#[derive(serde::Deserialize)]
struct ArtQuery {
    card: Option<String>,
}

impl Plugin for Sonos {
    fn name(&self) -> &str {
        "sonos"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type": "function", "function": {
            "name": "music",
            "description": "The house's Sonos speakers, ONLY when the request says Sonos or Spotify or names a room (pause the Sonos, turn up the kitchen, what's playing in the office, play some music on the Sonos, play Spotify chill mix): what's playing (now), pause, play (resume what a room already holds), start (begin music fresh, from a favorite or Spotify playlist it can name in `name`), next, previous, volume_up, volume_down, or volume with a level 0 to 100. A bare pause or skip, even 'pause the music', means the mirror's video (the video tool), and bare volume or louder the mirror's speaker (the volume tool), never the Sonos. Said Sonos with no room: the music on the mirror's widget. Pass room only when one was named.",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["now", "pause", "play", "start", "next", "previous", "volume_up", "volume_down", "volume"]},
                "room": {"type": "string", "description": "A Sonos room, e.g. kitchen"},
                "name": {"type": "string", "description": "For start: a favorite or playlist to play, when one was named"},
                "level": {"type": "number"}
            }, "required": ["action"]}
        }})).quiet(Quiet::except(&["now", "start"])).lookup()]
    }

    fn call<'a>(&'a self, _turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            self.0
                .act(
                    args["action"].as_str().unwrap_or("now"),
                    args["room"].as_str(),
                    args["level"].as_f64(),
                    args["name"].as_str(),
                )
                .await
        })
    }

    fn vocabulary_cues(&self) -> Vec<String> {
        ["sonos", "spotify", "favorites"].map(String::from).to_vec()
    }

    /// Favorite names, so Whisper is primed to hear them: "mint" is not a word otherwise.
    fn vocabulary(&self) -> Vec<crate::vocabulary::Entry> {
        self.0.favorite_entries()
    }

    fn widget_names(&self) -> Vec<WidgetName> {
        // shown while the Sonos plays
        vec![WidgetName {
            id: crate::sonos::WIDGET.into(),
            spoken: "music".into(),
            label: "the music widget".into(),
            aliases: ["music", "sonos", "now playing", "current music"].map(String::from).to_vec(),
        }]
    }

    fn art_paths(&self) -> Vec<String> {
        vec![crate::sonos::ART_PATH.into()]
    }

    fn start(&self, host: &Host) {
        tokio::spawn(crate::sonos::run(host.cfg.sonos.clone(), self.0.clone(), host.widgets.clone()));
    }

    /// The cover on the now-playing widget: senders can't set `art`, so the page only ever loads
    /// pictures glassd serves.
    fn routes(&self) -> Option<axum::Router> {
        let sonos = self.0.clone();
        Some(axum::Router::new().route(
            crate::sonos::ART_PATH,
            axum::routing::get(move |Query(q): Query<ArtQuery>| {
                let sonos = sonos.clone();
                async move {
                    match sonos.art(q.card.as_deref()).await {
                        Some((bytes, kind)) => {
                            ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "max-age=3600".into())], bytes)
                                .into_response()
                        }
                        None => StatusCode::NOT_FOUND.into_response(),
                    }
                }
            }),
        ))
    }
}
