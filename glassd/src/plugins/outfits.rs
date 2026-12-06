//! His spoken wardrobe and the weather-fitted picks (outfits.rs).

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::agent::Tools;
use crate::plugin::{Host, Plugin, Tool};

pub struct Outfits;

impl Plugin for Outfits {
    fn name(&self) -> &str {
        "outfits"
    }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type":"function","function":{
            "name": "outfit",
            "description": "Every wardrobe ask goes through this tool: add (\"add X to my outfits\") or remove (\"remove X from my outfits\") or wore (\"I'll wear that\") or suggest (\"what should I wear\", default) or list (\"show my outfits\"). A kit exists only after this tool answers Saved — never say a wardrobe changed without the call. suggest ranks his saved kits against the day (when today or tomorrow) and puts the top three on the glass; speak its reply as-is — it names only kits he actually saved. add gets: items (what he names, one string each), warm (light, mid, warm or heavy), name (his words for the kit; if he didn't name one it's made from the items), rain_ok false only when he says it won't take rain. remove and wore get: name — worn kits rest three days before being suggested again; with no kit named from context, ask which. He builds the wardrobe one spoken kit at a time; never invent one.",
            "parameters": {"type":"object","properties":{
                "action":{"type":"string","enum":["suggest","add","remove","wore","list"]},
                "when":{"type":"string","enum":["today","tomorrow"]},
                "name":{"type":"string"},
                "items":{"type":"array","items":{"type":"string"}},
                "warm":{"type":"string","enum":["light","mid","warm","heavy"]},
                "rain_ok":{"type":"boolean"}}}
        }}))]
    }

    fn start(&self, host: &Host) {
        crate::outfits::init(host.cfg.outfits_file.clone());
    }

    // Getting dressed: the picks read the shelf and the day; the writes are his words.
    fn call<'a>(&'a self, turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let action = args["action"].as_str().unwrap_or("suggest");
            let call = match action {
                "suggest" => match crate::weather::fetch(turn.weather()).await {
                    Ok(report) => crate::outfits::suggest(
                        &report,
                        args["when"].as_str().unwrap_or("today"),
                        turn.hub(),
                        turn.widgets(),
                    ),
                    Err(e) => Err(anyhow::anyhow!("couldn't get the weather for a pick ({e:#})")),
                },
                "list" => crate::outfits::list(turn.hub(), turn.widgets()),
                _ => crate::outfits::act(action, args),
            };
            match call {
                Ok(line) => line,
                Err(error) => format!("error: {error:#}"),
            }
        })
    }

    fn action_hints(&self) -> Vec<String> {
        ["outfit", "wardrobe", "i'll wear", "wear that"].map(String::from).to_vec()
    }
}
