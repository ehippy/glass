//! Public reference material for ordinary knowledge questions.
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};

use crate::{art::Art, hub::Hub};

pub const USER_AGENT: &str = "GlassMirror/1.0 (https://github.com/ehippy/glass)";
const WIKIPEDIA: &str = "https://en.wikipedia.org/w/api.php";
const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(6))
            .build()
            .expect("Wikipedia client")
    })
}

async fn articles(params: &[(&str, &str)]) -> anyhow::Result<Vec<Value>> {
    let result: Value = http()
        .get(WIKIPEDIA)
        .query(&[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("redirects", "1"),
            ("prop", "extracts|pageimages|pageprops|description"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exsentences", "3"),
            ("exlimit", "4"),
            ("piprop", "thumbnail|name"),
            ("pithumbsize", "500"),
            ("pilicense", "free"),
            ("pilimit", "4"),
        ])
        .query(params)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    anyhow::ensure!(result.get("error").is_none(), "Wikipedia rejected the article query");
    let mut pages: Vec<_> = result["query"]["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["pageid"].is_number() && p.get("missing").is_none())
        .cloned()
        .collect();
    pages.sort_by_key(|p| p["index"].as_u64().unwrap_or(0));
    Ok(pages)
}

fn disambiguation(page: &Value) -> bool {
    page["pageprops"].get("disambiguation").is_some()
}

fn date(claims: &Value, property: &str) -> Option<String> {
    let statement = claims[property]
        .as_array()?
        .iter()
        .filter(|s| s["rank"] != "deprecated" && s["mainsnak"]["datavalue"]["value"]["time"].is_string())
        .max_by_key(|s| s["rank"] == "preferred")?;
    let value = &statement["mainsnak"]["datavalue"]["value"];
    let time = value["time"].as_str()?.strip_prefix('+')?;
    let (year, rest) = time.split_once('-')?;
    if year.len() != 4 || !year.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if value["precision"].as_u64()? >= 11 {
        return chrono::NaiveDate::parse_from_str(&format!("{year}-{}", rest.get(..5)?), "%Y-%m-%d")
            .ok()
            .map(|d| d.format("%b %-d, %Y").to_string());
    }
    (value["precision"].as_u64()? >= 9).then(|| year.into())
}

async fn vitals(page: &Value) -> Vec<Value> {
    let Some(id) = page["pageprops"]["wikibase_item"]
        .as_str()
        .filter(|id| id.strip_prefix('Q').is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit())))
    else {
        return Vec::new();
    };
    let result = async {
        http()
            .get(WIKIDATA)
            .query(&[("action", "wbgetentities"), ("format", "json"), ("props", "claims"), ("ids", id)])
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await
    }
    .await;
    let Ok(result) = result else {
        return Vec::new();
    };
    let claims = &result["entities"][id]["claims"];
    [("Born", "P569"), ("Died", "P570")]
        .into_iter()
        .filter_map(|(label, property)| Some(json!({"label":label,"value":date(claims,property)?})))
        .collect()
}

fn compact(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head))
}

pub async fn show(topic: &str, hub: &Hub, art: Option<&Art>) -> anyhow::Result<Value> {
    let topic = topic.trim();
    anyhow::ensure!(!topic.is_empty() && topic.chars().count() <= 120, "expected one short public topic");
    let exact = articles(&[("titles", topic)]).await?;
    let page = if let Some(page) = exact.into_iter().next() {
        if disambiguation(&page) {
            return Ok(
                json!({"ambiguous":true, "topic":topic, "instruction":"Ask which subject they mean unless the conversation already resolves it."}),
            );
        }
        page
    } else {
        articles(&[("generator", "search"), ("gsrsearch", topic), ("gsrnamespace", "0"), ("gsrlimit", "4")])
            .await?
            .into_iter()
            .next()
            .context("no Wikipedia article found")?
    };
    if disambiguation(&page) {
        return Ok(json!({"ambiguous":true, "topic":topic, "instruction":"Ask which subject they mean."}));
    }
    let title = page["title"].as_str().context("Wikipedia returned an untitled page")?;
    let id = page["pageid"].as_u64().context("Wikipedia returned no article ID")?;
    let source = format!("https://en.wikipedia.org/?curid={id}");
    let description = compact(page["description"].as_str().unwrap_or_default(), 140);
    let excerpt = compact(page["extract"].as_str().unwrap_or_default(), 360);
    // its lead picture whatever its license, or a real picture from the page when the lead is only a logo
    let picture = match art {
        Some(art) => match crate::picture::article_picture(title, "500").await {
            Some(url) => art.cache_wikipedia(&url).await,
            None => None,
        },
        None => None,
    };
    let facts = vitals(&page).await;
    hub.send(json!({"t":"show", "scene":"wiki", "hold":40, "transient":true,
        "article":{"title":title,"description":description,"excerpt":excerpt,"image":picture,"source":source,"facts":facts}}));
    Ok(
        json!({"title":title,"description":description,"excerpt":excerpt,"facts":facts,"source":source,"card_sent":true}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_disambiguation_and_date_precision() {
        assert!(disambiguation(&json!({"pageprops":{"disambiguation":""}})));
        assert!(!disambiguation(&json!({"pageprops":{"wikibase_item":"Q23505"}})));
        let statement = |time, precision| json!({"rank":"normal","mainsnak":{"datavalue":{"value":{"time":time,"precision":precision}}}});
        let claims =
            json!({"P569":[statement("+1924-06-12T00:00:00Z", 11)],"P570":[statement("+2018-00-00T00:00:00Z",9)]});
        assert_eq!(date(&claims, "P569").as_deref(), Some("Jun 12, 1924"));
        assert_eq!(date(&claims, "P570").as_deref(), Some("2018"));
    }
    #[tokio::test]
    #[ignore = "uses public Wikipedia and Wikidata"]
    async fn george_bush_returns_ambiguity_or_a_card_with_a_portrait_and_vitals() {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let hub = Hub::new();
        let mut feed = hub.subscribe();
        let art = Art::new(&crate::config::Config::default().art);
        let ambiguous = show("George Bush", &hub, Some(&art)).await.unwrap();
        assert_eq!(ambiguous["ambiguous"], true);
        assert!(feed.try_recv().is_err());

        let result = show("George H. W. Bush", &hub, Some(&art)).await.unwrap();
        assert_eq!(result["title"], "George H. W. Bush");
        assert_eq!(result["facts"][0]["label"], "Born");
        assert_eq!(result["facts"][1]["label"], "Died");
        let crate::hub::Frame::Text(text) = feed.try_recv().unwrap() else { panic!("expected a card") };
        let card: Value = serde_json::from_str(&text).unwrap();
        let picture = card["article"]["image"].as_str().expect("Wikipedia portrait");
        let file = picture.trim_start_matches(crate::art::PATH).split('?').next().unwrap();
        assert!(art.get(file).is_some());
    }
}
