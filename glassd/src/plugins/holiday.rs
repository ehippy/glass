//! Holiday looks for the swarm (holiday.rs): the setting, the calendar, and "holiday mode off".

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Host, Plugin, Quiet, Tool};

pub struct Holiday(pub &'static crate::holiday::Holiday);

impl Plugin for Holiday {
    fn name(&self) -> &str {
        "holiday"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![
            Tool::new(json!({"type": "function", "function": {
                "name": "holiday",
                "description": "The mirror's holiday look (the swarm dressed up for the season, like Christmas lights): on, off, auto (each look in its season), or now (what it's set to).",
                "parameters": {"type": "object", "properties": {
                    "action": {"type": "string", "enum": ["on", "off", "auto", "now"]},
                    "look": {"type": "string", "description": "For on: which look (christmas, newyear, valentines, piday, maythe4th, july4, halloween, thanksgiving, birthday)"}
                }, "required": ["action"]}
            }}))
            .quiet(Quiet::except(&["now"]))
            .rules_only(),
        ]
    }

    fn call<'a>(&'a self, _turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(crate::holiday::act(args["action"].as_str().unwrap_or("now"), args["look"].as_str()))
    }

    fn start(&self, host: &Host) {
        self.0.run(host.widgets.hub().clone());
        self.0.refresh();
    }
}
