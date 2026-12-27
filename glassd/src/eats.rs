//! Dinner and grocery views from Geekpad Eats' versioned API, and the writes he asks for by voice:
//! the kitchen chat (out of / need / have something, a dinner on a night) and the live cart (add,
//! remove). Geekpad Eats never checks out; neither does she.
use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};

use crate::{art::Art, hub::Hub, widgets::Widgets};

pub use crate::config::Eats;

/// "17:10" -> "5:10 PM".
fn clock(hhmm: &str) -> Option<String> {
    let (h, m) = hhmm.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.get(..2)?.parse().ok()?);
    (h < 24 && m < 60)
        .then(|| format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }))
}

/// What kind of night a dinner is, in a few words (Eats' `kind`).
fn kind_words(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "easy" => "an easy night",
        "stretch" => "a stretch",
        "rotation" => "a favorite",
        "new" => "something new",
        _ => return None,
    })
}

/// Tonight's dinner as a story card: the dish, then when to start, how long, what kind of night,
/// and the side tray. No picture here; `show` adds glassd's copy.
fn tonight_story(today: &Value) -> Value {
    let t = &today["tonight"];
    let Some(title) = t["title"].as_str() else {
        return json!({"kind":"story","label":"Tonight's dinner","headline":"Nothing planned tonight",
            "sub":"Say what you're making and she'll put it on the plan."});
    };
    let mut first = Vec::new();
    if let Some(at) = t["start_by"].as_str().and_then(clock) {
        first.push(format!("Start by {at}"));
    }
    if let Some(min) = t["minutes"].as_u64() {
        first.push(format!("{min} min"));
    }
    if let Some(kind) = t["kind"].as_str().and_then(kind_words) {
        first.push(kind.into());
    }
    if t["veg"] == true {
        first.push("vegetarian".into());
    }
    let mut sub = first.join(" \u{00B7} ");
    if let Some(side) = t["side_tray"].as_str().filter(|s| !s.trim().is_empty()) {
        sub = format!("{sub}{}Side: {side}", if sub.is_empty() { "" } else { ". " });
    }
    json!({"kind":"story","label":"Tonight's dinner","headline":title,"sub":sub,
        "detail":t["weekday"].as_str().unwrap_or_default()})
}

/// The dinners ahead, tonight first, then the plan's later nights (never the ones gone by): rows
/// of "Fri · Plain Spaghetti" with the start time, and each dinner's photo link for its thumbnail.
fn ahead_rows(today: &Value, plan: &Value) -> Vec<(Value, Option<String>)> {
    let date = today["date"].as_str().unwrap_or_default();
    let row = |d: &Value, when: &str| -> (Value, Option<String>) {
        let title = d["title"].as_str().filter(|t| !t.trim().is_empty());
        let text = format!("{when} \u{00B7} {}", title.unwrap_or("Nothing planned"));
        let value = d["start_by"].as_str().and_then(clock).map(|c| c.replace(" PM", "").replace(" AM", "a"));
        let state = if title.is_none() { Some("idle") } else { None };
        (json!({"text":text,"value":value,"state":state}), d["photo_url"].as_str().map(str::to_string))
    };
    let mut rows = vec![row(&today["tonight"], "Tonight")];
    let mut later: Vec<&Value> = plan["dinners"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["date"].as_str().is_some_and(|d| d > date))
        .collect();
    later.sort_by_key(|d| d["date"].as_str().unwrap_or_default().to_string());
    for d in later.into_iter().take(6) {
        let day: String = d["weekday"].as_str().unwrap_or("?").chars().take(3).collect();
        rows.push(row(d, &day));
    }
    rows
}

/// A cart line's name without the trademark clutter: "Kroger® Mini Pepperoni" -> "Kroger Mini Pepperoni".
fn tidy(name: &str) -> String {
    name.replace(['\u{00AE}', '\u{2122}'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cart_rows(data: &Value) -> (Vec<Value>, &'static str) {
    let current = data["synced_at"].is_string() || data["last_success_at"].is_string();
    let Some(lines) = data["items"].as_array().filter(|_| current) else {
        return (vec![json!({"text":"Cart unavailable","state":"warn"})], "I don't have a current cart reading.");
    };
    let stale = data["stale"] == true;
    let line = if stale {
        "This is the last synced cart. It may be out of date."
    } else if lines.is_empty() {
        "The synced cart is empty."
    } else {
        "Here's the synced grocery cart."
    };
    let count = format!("{} item{}", lines.len(), if lines.len() == 1 { "" } else { "s" });
    let mut items = vec![json!({"text":if stale { format!("{count}, last synced") } else { count },
        "value":data["total"].as_str(),"state":if stale {"warn"} else {"ok"}})];
    let shown = if lines.len() > 11 { 10 } else { 11 };
    items.extend(
        lines
            .iter()
            .filter_map(|item| {
                let name = tidy(item["name"].as_str()?);
                let qty = item["qty"].as_u64().unwrap_or(1);
                let value =
                    if qty > 1 { Some(format!("\u{00D7}{qty}")) } else { item["price"].as_str().map(str::to_string) };
                Some(json!({"text":name,"value":value}))
            })
            .take(shown),
    );
    if lines.len() > 11 {
        items.push(json!({"text":"More in the cart","value":format!("+{}", lines.len() - 10)}));
    }
    (items, line)
}

fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?)
}

/// A POST to `/api/v1/<route>` with the token, if one's configured: (status, JSON body).
async fn post(cfg: &Eats, route: &str, body: Value) -> anyhow::Result<(u16, Value)> {
    anyhow::ensure!(!cfg.base_url.trim().is_empty(), "Geekpad Eats is not configured");
    let mut request = client()?.post(format!("{}/api/v1/{route}", cfg.base_url.trim_end_matches('/'))).json(&body);
    if let Some(path) = &cfg.token_file {
        let token = tokio::fs::read_to_string(path).await.context("reading the Geekpad Eats token file")?;
        request = request.bearer_auth(token.trim());
    }
    let response = request.send().await?;
    let status = response.status().as_u16();
    Ok((status, response.json().await.unwrap_or_default()))
}

/// What a write's answer means, in words for her to pass on.
fn write_result(action: &str, status: u16, body: &Value) -> String {
    let error = body["error"].as_str().unwrap_or("it didn't work");
    match (action, status) {
        ("say", 200) => {
            let done: Vec<&str> = body["done"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let reply = body["reply"].as_str().unwrap_or_default();
            if done.is_empty() {
                format!("Eats says: {reply} (nothing changed)")
            } else {
                format!("Eats says: {reply} Done: {}.", done.join("; "))
            }
        }
        ("add", 202) => format!(
            "Adding {} ×{} to the King Soopers cart; it shows in the cart within a minute or two.",
            body["item"].as_str().unwrap_or("it"),
            body["qty"].as_u64().unwrap_or(1)
        ),
        ("remove", 202) => format!("Taking {} out of the cart.", body["name"].as_str().unwrap_or("it")),
        ("remove", 409) => {
            let names: Vec<&str> = body["matches"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            format!("More than one line matches: {}. Ask which.", names.join(", "))
        }
        ("remove", 404) => "Nothing in the cart by that name.".into(),
        (_, 404) => "Geekpad Eats doesn't take that yet (its API needs updating).".into(),
        _ => format!("error: {error}"),
    }
}

/// A write he asked for: `say` (his words to the kitchen chat), `add` (item, qty) or `remove` (name).
pub async fn write(cfg: &Eats, action: &str, args: &Value) -> anyhow::Result<String> {
    let text = |key: &str| args[key].as_str().unwrap_or_default().trim().to_string();
    let (route, body) = match action {
        "say" => ("say", json!({"text": text("text")})),
        "add" => {
            ("cart/add", json!({"item": text("item"), "qty": args["qty"].as_u64().unwrap_or(1), "actor": "glass"}))
        }
        "remove" => ("cart/remove", json!({"name": text("name")})),
        _ => anyhow::bail!("expected say, add or remove"),
    };
    anyhow::ensure!(body.as_object().unwrap().values().any(|v| v.as_str().is_some_and(|s| !s.is_empty())), "say what");
    let (status, answer) = post(cfg, route, body).await?;
    Ok(write_result(action, status, &answer))
}

async fn get(cfg: &Eats, route: &str) -> anyhow::Result<Value> {
    anyhow::ensure!(!cfg.base_url.trim().is_empty(), "Geekpad Eats is not configured");
    let mut request = client()?.get(format!("{}/api/v1/{route}", cfg.base_url.trim_end_matches('/')));
    if let Some(path) = &cfg.token_file {
        let token = tokio::fs::read_to_string(path).await.context("reading the Geekpad Eats token file")?;
        request = request.bearer_auth(token.trim());
    }
    Ok(request.send().await?.error_for_status()?.json().await?)
}

pub async fn show(cfg: &Eats, what: &str, hub: &Hub, widgets: &Widgets, art: Option<&Art>) -> anyhow::Result<String> {
    let (widget, line) = match what {
        "tonight" => {
            let today = get(cfg, "today").await?;
            let mut story = tonight_story(&today);
            if let (Some(art), Some(url)) = (art, today["tonight"]["photo_url"].as_str()) {
                story["art"] = art.cache_large(url).await.into();
            }
            let line = today["tonight"]["title"]
                .as_str()
                .map(|t| format!("Tonight is {t}."))
                .unwrap_or_else(|| "There's no dinner planned for tonight.".into());
            (story, line)
        }
        "week" => {
            let (today, plan) = tokio::join!(get(cfg, "today"), get(cfg, "plans/current"));
            let (today, plan) = (today?, plan.unwrap_or_default());
            let mut rows = Vec::new();
            for (mut row, photo) in ahead_rows(&today, &plan) {
                if let (Some(art), Some(url)) = (art, photo) {
                    // he asked for the week now, so a recent failure of the photo host doesn't hide
                    // the photos from him as well
                    row["art"] = art.cache_asked(&url).await.into();
                }
                rows.push(row);
            }
            let planned = rows.iter().skip(1).filter(|r| r["state"].is_null()).count();
            (
                json!({"kind":"list","label":"Dinners ahead","items":rows}),
                format!("Here are the dinners ahead: {planned} planned after tonight."),
            )
        }
        "cart" => {
            let data = get(cfg, "cart").await?;
            let (rows, line) = cart_rows(&data);
            (json!({"kind":"list","label":"Grocery cart","items":rows}), line.to_string())
        }
        _ => anyhow::bail!("expected tonight, week, or cart"),
    };
    let mut widget = widget;
    widget["icon"] = "basket".into();
    widget["size"] = "wide".into();
    widget["ttl"] = 300.into();
    widget["tier"] = "ambient".into();
    let incoming = serde_json::from_value(widget)?;
    widgets.put("eats", what, incoming).map_err(anyhow::Error::msg)?;
    hub.send(json!({"t":"show","scene":"widget","target":format!("sender/eats/{what}")}));
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_answers_read_as_words() {
        let said = json!({"reply":"Tacos it is.","done":["Thursday: Tacos"]});
        assert_eq!(write_result("say", 200, &said), "Eats says: Tacos it is. Done: Thursday: Tacos.");
        assert!(write_result("say", 200, &json!({"reply":"Sounds good.","done":[]})).contains("nothing changed"));
        assert!(write_result("add", 202, &json!({"item":"salsa","qty":2})).starts_with("Adding salsa ×2"));
        assert_eq!(
            write_result("remove", 409, &json!({"matches":["Tortilla Chips","Tortilla Wraps"]})),
            "More than one line matches: Tortilla Chips, Tortilla Wraps. Ask which."
        );
        assert!(write_result("say", 404, &json!({"error":"not found"})).contains("needs updating"));
        assert_eq!(write_result("add", 503, &json!({"error":"box down"})), "error: box down");
    }

    #[test]
    fn the_plan_runs_forward_from_tonight() {
        let today = json!({"date":"2026-12-03","tonight":{"title":"Breakfast for Dinner","start_by":"17:10","photo_url":"http://e/p/1"}});
        let plan = json!({"dinners":[
            {"date":"2026-12-02","weekday":"Wednesday","title":"Gone by"},
            {"date":"2026-12-05","weekday":"Saturday","title":"Kebabs","start_by":"16:15"},
            {"date":"2026-12-04","weekday":"Friday","title":"Plain Spaghetti","start_by":"17:10","photo_url":"http://e/p/2"},
            {"date":"2026-12-10","weekday":"Thursday","title":null}]});
        let rows = ahead_rows(&today, &plan);
        let texts: Vec<_> = rows.iter().map(|(r, _)| r["text"].as_str().unwrap().to_string()).collect();
        assert_eq!(
            texts,
            [
                "Tonight \u{00B7} Breakfast for Dinner",
                "Fri \u{00B7} Plain Spaghetti",
                "Sat \u{00B7} Kebabs",
                "Thu \u{00B7} Nothing planned"
            ]
        );
        assert_eq!(rows[0].0["value"], "5:10");
        assert_eq!(rows[1].1.as_deref(), Some("http://e/p/2"));
        assert_eq!(rows[3].0["state"], "idle");
        // an old plan adds nothing after tonight
        assert_eq!(ahead_rows(&today, &json!({"dinners":[{"date":"2026-11-30","title":"Old"}]})).len(), 1);
    }

    #[test]
    fn tonight_reads_as_a_story() {
        let today = json!({"tonight":{"title":"Plain Spaghetti","start_by":"17:10","minutes":20,"kind":"easy","veg":true,
            "side_tray":"Italian sausage crumble tray","weekday":"Friday"}});
        let s = tonight_story(&today);
        assert_eq!(
            (s["kind"].as_str(), s["headline"].as_str(), s["detail"].as_str()),
            (Some("story"), Some("Plain Spaghetti"), Some("Friday"))
        );
        assert_eq!(
            s["sub"],
            "Start by 5:10 PM \u{00B7} 20 min \u{00B7} an easy night \u{00B7} vegetarian. Side: Italian sausage crumble tray"
        );
        assert_eq!(tonight_story(&json!({"tonight":{}}))["headline"], "Nothing planned tonight");
        assert_eq!(
            (clock("09:05").as_deref(), clock("12:30").as_deref(), clock("x")),
            (Some("9:05 AM"), Some("12:30 PM"), None)
        );
    }

    #[test]
    fn cart_rows_lead_with_the_count_and_total() {
        let cart = json!({"synced_at":"2026-12-03","total":"$116.42","items":[{"name":"Kroger\u{00AE} Mini Pepperoni","price":"$3.19","qty":1},{"name":"Bananas","price":"$1.20","qty":3}]});
        let (rows, _) = cart_rows(&cart);
        assert_eq!((rows[0]["text"].as_str(), rows[0]["value"].as_str()), (Some("2 items"), Some("$116.42")));
        assert_eq!(
            (rows[1]["text"].as_str(), rows[1]["value"].as_str()),
            (Some("Kroger Mini Pepperoni"), Some("$3.19"))
        );
        assert_eq!(rows[2]["value"], "\u{00D7}3");
        assert_eq!(cart_rows(&json!({"items":[]})).0[0]["text"], "Cart unavailable");
        assert_eq!(cart_rows(&json!({"items":[],"synced_at":"x","stale":true})).0[0]["state"], "warn");
    }
}
