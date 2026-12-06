//! Geekpad Eats (eats.rs): tonight's dinner, the week's meals and the King Soopers cart.

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Plugin, Tool};

pub struct Eats(pub crate::config::Eats);

impl Plugin for Eats {
    fn name(&self) -> &str {
        "eats"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type": "function", "function": {
            "name": "geekpadeats", "description": "Geekpad Eats, the household's meal planner and King Soopers cart. action show (default): what = tonight, week (the meal plan) or cart (the last synced cart). action say: his words about food at home, passed as said in text: running out or needing something (\"we're out of tortillas\", \"we need apples\": onto the next order), having something (\"we still have eggs\"), or a dinner on a night (\"put tacos on Thursday\", \"we're having pizza tonight\"); pass on its reply. action add: item (and qty, default 1) straight into the live King Soopers cart, for \"add salsa to the cart\". action remove: name of a cart line to take out (\"take the salsa out of the cart\"); if several match, ask which. Nobody checks out but him, in the King Soopers app.",
            "parameters":{"type":"object","properties":{"action":{"type":"string","enum":["show","say","add","remove"]},
                "what":{"type":"string","enum":["tonight","week","cart"]},"text":{"type":"string"},"item":{"type":"string"},
                "qty":{"type":"integer"},"name":{"type":"string"}}}
        }}))]
    }

    fn call<'a>(&'a self, turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            match args["action"].as_str().unwrap_or("show") {
                "show" => match crate::eats::show(
                    &self.0,
                    args["what"].as_str().unwrap_or("tonight"),
                    turn.hub(),
                    turn.widgets(),
                    turn.art(),
                )
                .await
                {
                    Ok(line) => line,
                    Err(error) => {
                        tracing::warn!("Geekpad Eats read: {error}");
                        "I couldn't get the current Geekpad Eats view.".into()
                    }
                },
                action => match crate::eats::write(&self.0, action, args).await {
                    Ok(line) => line,
                    Err(error) => {
                        tracing::warn!("Geekpad Eats {action}: {error:#}");
                        format!("error: Geekpad Eats didn't answer ({error})")
                    }
                },
            }
        })
    }
}
