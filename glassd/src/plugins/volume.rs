//! The mirror's own speaker and her voice's level (volume.rs).

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Plugin, Quiet, Tool};

pub struct Volume;

impl Plugin for Volume {
    fn name(&self) -> &str {
        "volume"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type": "function", "function": {
            "name": "volume",
            "description": "The mirror's own speaker, which carries your voice and any video: now (the speaker's level and your voice's), up, down, or set with a level 0 to 100. For turn it up, louder, quieter, set the volume to 70, what volume is the mirror at. A level asked for holds until the next day/night switch. Your voice alone, under the speaker (the video stays as it is): voice_up, voice_down, voice_set with a level, for talk quieter, speak up, your voice is too loud, you're too loud (never for stop talking, be quiet or shut up: those end your reply, so just stop). Not the Sonos (that's the music tool, when Sonos or a room is named).",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["now", "up", "down", "set", "voice_up", "voice_down", "voice_set"]},
                "level": {"type": "number", "description": "For set and voice_set: 0 to 100 (a percentage)"}
            }, "required": ["action"]}
        }})).quiet(Quiet::except(&["now"]))]
    }

    fn call<'a>(&'a self, _turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(crate::volume::act(args["action"].as_str().unwrap_or("now"), args["level"].as_f64()))
    }
}
