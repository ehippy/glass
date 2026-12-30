//! Pictures and reference cards full screen: `show_picture` (picture.rs) and `wikipedia` (wiki.rs),
//! plus art gallery mode (`art_slideshow`, gallery.rs) — the endless public-domain slideshow.

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::gallery::Gallery;
use crate::plugin::{Plugin, Tool};

#[derive(Default)]
pub struct Pictures {
    gallery: Gallery,
}

impl Plugin for Pictures {
    fn name(&self) -> &str {
        "pictures"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type":"function","function":{
            "name": "show_picture",
            "description": "Show a picture full screen on the mirror. subject: what to show, in a few words (\"capybara\", \"Eiffel Tower at night\", \"Saturn\"). source: wikipedia for a named person, place, thing or famous work's picture (\"The Starry Night\", \"Neon Genesis Evangelion\"); photo for a scene or description (\"a red fox in snow\", \"a foggy forest\": openly licensed photos, then Wikimedia Commons); art for paintings and artworks by an artist or kind (\"a Monet\", \"Japanese woodblock prints\": the Art Institute of Chicago's public-domain collection); space for astronomy and spaceflight (\"the Pillars of Creation\", \"an Apollo launch\": NASA's image library); commons for Wikimedia Commons only; auto (default) tries the article, then photos. url: a link he gave, either a picture or a page (an article, a site), whose own picture is shown; it wins, and subject becomes its caption. caption: optional words under it (defaults to the article or file title). seconds: how long it stays up (default 60). Dismiss it with dismiss_screen. For an endless slideshow of paintings that stays up until it's stopped, use art_slideshow instead.",
            "parameters":{"type":"object","properties":{"subject":{"type":"string"},"source":{"type":"string","enum":["auto","wikipedia","commons"]},
                "url":{"type":"string"},"caption":{"type":"string"},"seconds":{"type":"integer"}}}
        }})), Tool::new(json!({"type":"function","function":{
            "name": "wikipedia",
            "description": "Look up a public topic and send a visual Wikipedia card with a portrait or illustration when available, the article title, and key facts. Use for ordinary who/what/where knowledge questions. If the response is ambiguous, clarify before choosing a specific article. Return only the main public subject name as topic, or an empty topic if this looks personal, private, or unrelated to public knowledge.",
            "parameters": {"type":"object","properties":{"topic":{"type":"string"}},"required":["topic"]}
        }})).lookup(), Tool::new(json!({"type":"function","function":{
            "name": "art_slideshow",
            "description": "Art gallery mode: action start shows public-domain paintings from the Art Institute of Chicago on the glass, a new one about every 45 seconds, endlessly, until it's stopped. Use for requests like start an art slideshow, art gallery mode, keep showing me paintings. It never falls back to the ambient screen on its own. action stop ends the gallery and returns to the normal display; dismiss_screen ends it too. The gallery opens on the painting the result names — say only that.",
            "parameters":{"type":"object","properties":{"action":{"type":"string","enum":["start","stop"]}},"required":["action"]}
        }}))]
    }

    fn call<'a>(&'a self, turn: &'a Tools, tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            if tool == "wikipedia" {
                return match crate::wiki::show(args["topic"].as_str().unwrap_or_default(), turn.hub(), turn.art()).await
                {
                    Ok(result) => result.to_string(),
                    Err(error) => format!("error: Wikipedia reference unavailable ({error:#})"),
                };
            }
            if tool == "art_slideshow" {
                return if args["action"].as_str().unwrap_or("start") == "stop" {
                    self.gallery.stop(turn.hub()).to_string()
                } else {
                    match turn.art() {
                        None => "error: pictures are off ([art] in glassd.toml)".into(),
                        Some(art) => match self.gallery.start(art, turn.hub()).await {
                            Ok(spoken) => spoken,
                            Err(error) => format!("error: {error:#}"),
                        },
                    }
                };
            }
            match crate::picture::show(args, turn.hub(), turn.art()).await {
                Ok(result) => result.to_string(),
                Err(error) => format!("error: {error:#}"),
            }
        })
    }

    fn display_sent(&self, msg: &Value) {
        // any dismiss — voice, button, API — ends the gallery: it never repaints a screen he
        // just cleared. This only flips a flag, so the send hook holds nothing its caller waits on.
        if msg["t"] == "dismiss_screen" {
            self.gallery.dismissed();
        }
    }

    fn prompt(&self) -> Option<String> {
        Some("For a public knowledge question, call wikipedia once with the main topic.".into())
    }
}
