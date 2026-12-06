//! Video on the mirror (video.rs): the `video` tool, and `media`, the bare "pause" / "louder" /
//! "what's playing" of rules.toml, which mean whatever the mirror itself is playing.

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Plugin, Quiet, Tool};

pub struct Video;

const QUIET: [&str; 14] = [
    "pause",
    "resume",
    "stop",
    "next",
    "previous",
    "seek",
    "volume",
    "volume_up",
    "volume_down",
    "mute",
    "unmute",
    "full_screen",
    "subtitles",
    "audio",
];

impl Plugin for Video {
    fn name(&self) -> &str {
        "video"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![
            Tool::new(json!({"type": "function", "function": {
            "name": "video",
            "description": "Video on the mirror: play a show from the home library or a YouTube video, random (something from the library at random: 'play something', 'a random movie' with kind movie, 'a random episode of the Simpsons' with that query; it avoids what's on, so 'something else' works), then pause, resume, stop, next / previous episode, seek by seconds (negative goes back), the video's own level (volume 0 to 100, volume_up / volume_down) only when the video is named ('turn the video down'), mute / unmute (the video's sound alone: 'mute the video', 'unmute it'; your voice stays), full_screen (make the video fill the screen again after it was put in a corner or on the shelf), or now (what's on). For play Cowboy Bebop, watch season 2 episode 3 of Firefly, put on lofi from YouTube, pause the video, stop the show. The library has shows and movies; a show picks up where it left off. Pass source youtube only when YouTube is named; anything else goes to the library, and if it isn't there say so (don't retry it on YouTube unless asked). Skipping past the end is refused with how much is left. Bare pause, stop and skip mean the mirror's video; bare volume, louder, 'turn it up' are the volume tool; only Sonos or a named room means the speakers (the music tool). The video's languages: subtitles (on true/false, language to pick which: 'English subtitles', 'subtitles off'), audio (language: 'switch to Japanese audio', 'the English dub'; none for the next track), tracks (what audio and subtitle languages it has, which are on). Subtitles while a video plays mean the video's; with none playing, captions are set_captions.",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["play", "random", "pause", "resume", "stop", "next", "previous", "seek", "volume", "volume_up", "volume_down", "mute", "unmute", "full_screen", "subtitles", "audio", "tracks", "now"]},
                "query": {"type": "string", "description": "For play: the show (with any season / episode), a YouTube search, or a link. For random: a show to pick an episode of, or leave it out"},
                "kind": {"type": "string", "enum": ["any", "show", "movie"], "description": "For random with no show: a movie, a show, or anything"},
                "source": {"type": "string", "enum": ["library", "youtube", "url"]},
                "seconds": {"type": "number"},
                "level": {"type": "number"},
                "on": {"type": "boolean", "description": "For subtitles: false turns them off"},
                "language": {"type": "string", "description": "For subtitles or audio: the language asked for, e.g. English, Japanese"}
            }, "required": ["action"]}
        }})).quiet(Quiet::only(&QUIET)).lookup(),
            Tool::new(json!({"type":"function","function":{"name":"media","parameters":{"type":"object","properties":{}}}}))
                .quiet(Quiet::except(&["now"]))
                .rules_only(),
        ]
    }

    fn call<'a>(&'a self, turn: &'a Tools, tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            if tool == "video" {
                return crate::video::act(args).await;
            }
            // Bare commands from rules ("pause", "louder", "what's playing"): they mean the mirror.
            // The Sonos only answers to "Sonos" or a room by name (the music tool), never to these.
            let action = args["action"].as_str().unwrap_or("now");
            let video = match crate::video::get() {
                Some(v) if v.playing().await => Some(v),
                _ => None,
            };
            match (video, action) {
                (Some(v), _) => {
                    let action = if action == "play" { "resume" } else { action };
                    v.act(&json!({"action": action, "level": args["level"], "on": args["on"], "language": args["language"]}))
                        .await
                }
                // "subtitles on" with no video: her own captions
                (None, "subtitles") => {
                    let on = args["on"].as_bool() != Some(false);
                    turn.hub().send(json!({"t": "captions", "on": on}));
                    if on { "Captions are on.".into() } else { "Captions are off.".into() }
                }
                // a question is harmless: with no video, say what the speakers are playing
                (None, "now") if crate::plugin::registry().has_tool("music") => {
                    turn.dispatch("music", &json!({"action": "now"})).await
                }
                (None, _) => "Nothing's playing on the mirror. Say Sonos, or a room, for the speakers.".into(),
            }
        })
    }

    fn action_hints(&self) -> Vec<String> {
        ["video", "youtube", "watch", "play "].map(String::from).to_vec()
    }
}
