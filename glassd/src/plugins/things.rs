//! Things 3's Today list (things.rs): the `todo` tool, the to-do widget, and the morning brief's to-dos.

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Host, Plugin, Tool, WidgetName};

pub struct Things(pub crate::things::Things);

impl Plugin for Things {
    fn name(&self) -> &str {
        "things"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type": "function", "function": {
            "name": "todo",
            "description": "Patrick's to-dos in Things 3 (the app on his phone), its Today list: list reads it, add puts a new to-do on today (text = its title, in his words), done checks off the one matching text. For 'add milk to my list' or 'remind me to call the vet', use add here, not put_widget or create_note.",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["list", "add", "done"]},
                "text": {"type": "string"}
            }, "required": ["action"]}
        }})).lookup()]
    }

    fn call<'a>(&'a self, _turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move { self.0.act(args["action"].as_str().unwrap_or("list"), args["text"].as_str()).await })
    }

    fn widget_names(&self) -> Vec<WidgetName> {
        vec![WidgetName {
            id: crate::things::WIDGET.into(),
            spoken: "to-dos".into(),
            label: "your to-do list".into(),
            aliases: ["todo", "todos", "to-dos", "things"].map(String::from).to_vec(),
        }]
    }

    fn start(&self, host: &Host) {
        tokio::spawn(crate::things::run(host.cfg.things.clone(), self.0.clone(), host.widgets.clone()));
    }

    fn todos(&self) -> BoxFuture<'_, Option<Vec<String>>> {
        Box::pin(async { self.0.fetch().await.ok().map(|t| t.into_iter().map(|t| t.title).collect()) })
    }
}
