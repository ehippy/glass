//! A picture on the glass, full screen, of whatever was asked for. Sources, all free and keyless:
//! a Wikipedia article's picture, Openverse (openly licensed photos from Flickr, museums and more),
//! Wikimedia Commons, the Art Institute of Chicago, NASA's image library, or a link (a picture, or
//! a page whose own picture is used). glassd fetches and re-encodes it (see art.rs); the page only
//! ever loads it from glassd.
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};

use crate::{art::Art, hub::Hub};

const WIKIPEDIA: &str = "https://en.wikipedia.org/w/api.php";
const COMMONS: &str = "https://commons.wikimedia.org/w/api.php";
const OPENVERSE: &str = "https://api.openverse.org/v1/images/";
const AIC: &str = "https://api.artic.edu/api/v1/artworks/search";
/// The whole collection as a plain listing. The search endpoint refuses to page past about twenty
/// pages and the endless gallery lives past that; the listing serves any page there is.
const AIC_LISTING: &str = "https://api.artic.edu/api/v1/artworks";
const NASA: &str = "https://images-api.nasa.gov/search";
/// Wikimedia's thumbnail width asked for: as wide as the glass is tall is plenty.
const WIDTH: &str = "1600";
/// How long a picture stays up unless asked otherwise.
const HOLD: u64 = 60;
/// A picture whose short side is under this is a logo or an icon, not a picture of the thing.
const SMALLEST: u64 = 200;
/// Candidates tried before giving up (each a download).
const TRIES: usize = 6;

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(crate::wiki::USER_AGENT)
            .timeout(Duration::from_secs(8))
            .build()
            .expect("picture client")
    })
}

/// For sites other than Wikimedia's: some refuse a user agent with a link in it.
fn plain_http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(crate::art::PLAIN_AGENT)
            .timeout(Duration::from_secs(8))
            .build()
            .expect("picture client")
    })
}

/// One picture found: where it is, what to call it, whose it is, and the page it came from.
#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) url: String,
    pub(crate) caption: String,
    pub(crate) credit: String,
    pub(crate) source: String,
}

/// A title that's really a file name, made readable: "Red_fox (3 of 3).jpg" -> "Red fox (3 of 3)".
fn tidy(title: &str) -> String {
    let title = title.trim().trim_start_matches("File:");
    let title = match title.rsplit_once('.') {
        Some((name, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "tif" | "tiff"
            ) =>
        {
            name
        }
        _ => title,
    };
    title.replace('_', " ")
}

fn bitmap(mime: Option<&str>) -> bool {
    matches!(mime, Some("image/jpeg" | "image/png" | "image/webp"))
}

/// The thumbnail `prop=pageimages` gives for the first page: its URL and size.
fn lead_thumb(result: &Value) -> Option<(String, u64, u64)> {
    let page = result["query"]["pages"].as_array()?.first()?;
    let t = &page["thumbnail"];
    Some((t["source"].as_str()?.into(), t["width"].as_u64().unwrap_or(0), t["height"].as_u64().unwrap_or(0)))
}

/// The largest real picture among an article's files (`generator=images&prop=imageinfo`).
fn best_page_image(result: &Value) -> Option<String> {
    result["query"]["pages"]
        .as_array()?
        .iter()
        .filter_map(|p| {
            let info = p["imageinfo"].as_array()?.first()?;
            let (w, h) = (info["width"].as_u64()?, info["height"].as_u64()?);
            (bitmap(info["mime"].as_str()) && w.min(h) >= SMALLEST)
                .then_some((w * h, info["thumburl"].as_str().or(info["url"].as_str())?))
        })
        .max_by_key(|(area, _)| *area)
        .map(|(_, url)| url.to_string())
}

/// An article's picture at `width`: its lead picture, whatever its license, unless that's only a
/// logo (Neon Genesis Evangelion's is its title lettering), then the largest picture on the page.
pub async fn article_picture(title: &str, width: &str) -> Option<String> {
    let lead = query(
        WIKIPEDIA,
        &[
            ("titles", title),
            ("prop", "pageimages"),
            ("piprop", "thumbnail"),
            ("pithumbsize", width),
            ("pilicense", "any"),
        ],
    )
    .await
    .ok()
    .as_ref()
    .and_then(lead_thumb);
    if let Some((url, w, h)) = &lead
        && (*w).min(*h) >= SMALLEST
    {
        return Some(url.clone());
    }
    let files = query(
        WIKIPEDIA,
        &[
            ("titles", title),
            ("generator", "images"),
            ("gimlimit", "50"),
            ("prop", "imageinfo"),
            ("iiprop", "url|mime|size"),
            ("iiurlwidth", width),
        ],
    )
    .await
    .ok();
    files.as_ref().and_then(best_page_image).or(lead.map(|(url, _, _)| url))
}

/// The best photos from a Commons file search (`prop=imageinfo`): bitmaps, not tiny ones.
fn commons_pictures(result: &Value) -> Vec<Found> {
    let mut files: Vec<&Value> = result["query"]["pages"].as_array().into_iter().flatten().collect();
    files.sort_by_key(|p| p["index"].as_u64().unwrap_or(0));
    files
        .into_iter()
        .filter_map(|p| {
            let info = p["imageinfo"].as_array()?.first()?;
            let big = info["width"].as_u64().unwrap_or(0).max(info["height"].as_u64().unwrap_or(0)) >= 640;
            if !bitmap(info["mime"].as_str()) || !big {
                return None;
            }
            let url = info["thumburl"].as_str().or(info["url"].as_str())?;
            let caption = tidy(p["title"].as_str()?);
            Some(Found {
                url: url.into(),
                caption,
                credit: "Wikimedia Commons".into(),
                source: info["descriptionurl"].as_str().unwrap_or_default().into(),
            })
        })
        .collect()
}

/// Openverse results: photos big enough to fill the glass, in a format we can show.
fn openverse_pictures(result: &Value) -> Vec<Found> {
    result["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let kind = r["filetype"].as_str().unwrap_or("jpg");
            let big = r["width"].as_u64().is_none_or(|w| w.max(r["height"].as_u64().unwrap_or(0)) >= 800);
            if !matches!(kind, "jpg" | "jpeg" | "png" | "webp") || !big {
                return None;
            }
            let provider = r["source"].as_str().or(r["provider"].as_str()).unwrap_or("Openverse");
            let credit = match r["creator"].as_str().filter(|c| !c.trim().is_empty()) {
                Some(who) => format!("{who} \u{00B7} {provider}"),
                None => provider.into(),
            };
            Some(Found {
                url: r["url"].as_str()?.into(),
                caption: tidy(r["title"].as_str().unwrap_or_default()),
                credit,
                source: r["foreign_landing_url"].as_str().unwrap_or_default().into(),
            })
        })
        .collect()
}

/// Public-domain works at the Art Institute of Chicago, through its IIIF image server.
fn aic_pictures(result: &Value) -> Vec<Found> {
    result["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let image = a["image_id"].as_str()?;
            let artist = a["artist_title"].as_str().unwrap_or("Unknown artist");
            Some(Found {
                url: format!("https://www.artic.edu/iiif/2/{image}/full/1686,/0/default.jpg"),
                caption: a["title"].as_str().unwrap_or_default().into(),
                credit: format!("{artist} \u{00B7} Art Institute of Chicago"),
                source: format!("https://www.artic.edu/artworks/{}", a["id"]),
            })
        })
        .collect()
}

/// NASA image library results, at their "large" size (the search links a small preview).
fn nasa_pictures(result: &Value) -> Vec<Found> {
    result["collection"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let data = item["data"].as_array()?.first()?;
            let preview = item["links"].as_array()?.iter().find(|l| l["render"] == "image")?["href"].as_str()?;
            let url = match preview.rsplit_once('~') {
                Some((stem, rest)) => format!("{stem}~large.{}", rest.rsplit_once('.').map_or("jpg", |(_, ext)| ext)),
                None => preview.into(),
            };
            Some(Found {
                url,
                caption: data["title"].as_str().unwrap_or_default().into(),
                credit: "NASA".into(),
                source: format!("https://images.nasa.gov/details/{}", data["nasa_id"].as_str().unwrap_or_default()),
            })
        })
        .collect()
}

/// A page's own picture: its `og:image` (or `twitter:image`), as a page shares itself.
fn page_picture(html: &str, base: &reqwest::Url) -> Option<String> {
    let attr = |tag: &str, name: &str| {
        let at = tag.find(&format!("{name}="))? + name.len() + 1;
        let quote = tag[at..].chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let rest = &tag[at + 1..];
        Some(rest[..rest.find(quote)?].replace("&amp;", "&"))
    };
    html.split("<meta")
        .skip(1)
        .filter_map(|tag| {
            let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
            let key = attr(tag, "property").or_else(|| attr(tag, "name"))?;
            let rank = match key.as_str() {
                "og:image" | "og:image:url" | "og:image:secure_url" => 0,
                "twitter:image" => 1,
                _ => return None,
            };
            Some((rank, base.join(&attr(tag, "content")?).ok()?.to_string()))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, url)| url)
}

async fn query(api: &str, params: &[(&str, &str)]) -> anyhow::Result<Value> {
    let result: Value = http()
        .get(api)
        .query(&[("action", "query"), ("format", "json"), ("formatversion", "2"), ("redirects", "1")])
        .query(params)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    anyhow::ensure!(result.get("error").is_none(), "Wikimedia rejected the query");
    Ok(result)
}

async fn get(api: &str, params: &[(&str, &str)]) -> anyhow::Result<Value> {
    Ok(plain_http().get(api).query(params).send().await?.error_for_status()?.json().await?)
}

async fn wikipedia(subject: &str) -> anyhow::Result<Vec<Found>> {
    let exact = query(WIKIPEDIA, &[("titles", subject), ("prop", "pageprops")]).await?;
    let page =
        exact["query"]["pages"].as_array().and_then(|p| p.first()).filter(|p| p.get("missing").is_none()).cloned();
    let page = match page {
        Some(page) => page,
        None => query(
            WIKIPEDIA,
            &[
                ("generator", "search"),
                ("gsrsearch", subject),
                ("gsrnamespace", "0"),
                ("gsrlimit", "1"),
                ("prop", "pageprops"),
            ],
        )
        .await?["query"]["pages"]
            .as_array()
            .and_then(|p| p.first())
            .cloned()
            .context("no Wikipedia article")?,
    };
    anyhow::ensure!(page["pageprops"].get("disambiguation").is_none(), "that name means several things; say which");
    let title = page["title"].as_str().context("untitled article")?;
    Ok(article_picture(title, WIDTH)
        .await
        .map(|url| Found {
            url,
            caption: title.into(),
            credit: "Wikipedia".into(),
            source: format!("https://en.wikipedia.org/?curid={}", page["pageid"]),
        })
        .into_iter()
        .collect())
}

async fn commons(subject: &str) -> anyhow::Result<Vec<Found>> {
    let search = format!("{subject} filetype:bitmap");
    Ok(commons_pictures(
        &query(
            COMMONS,
            &[
                ("generator", "search"),
                ("gsrsearch", &search),
                ("gsrnamespace", "6"),
                ("gsrlimit", "8"),
                ("prop", "imageinfo"),
                ("iiprop", "url|mime|size"),
                ("iiurlwidth", WIDTH),
            ],
        )
        .await?,
    ))
}

async fn openverse(subject: &str) -> anyhow::Result<Vec<Found>> {
    Ok(openverse_pictures(&get(OPENVERSE, &[("q", subject), ("page_size", "10"), ("mature", "false")]).await?))
}

async fn art_institute(subject: &str) -> anyhow::Result<Vec<Found>> {
    Ok(aic_pictures(
        &get(
            AIC,
            &[
                ("q", subject),
                ("query[term][is_public_domain]", "true"),
                ("fields", "id,title,artist_title,image_id"),
                ("limit", "5"),
            ],
        )
        .await?,
    ))
}

/// One page of public-domain works for the endless gallery (see gallery.rs): a slice of the
/// museum's whole-collection listing, keeping the public-domain works (the listing serves the
/// pages the search refuses to page to). Returns the works with pictures and the number of pages
/// the listing spans.
pub(crate) async fn public_domain_art(page: u32) -> anyhow::Result<(Vec<Found>, u32)> {
    let page = page.to_string();
    let data = get(
        AIC_LISTING,
        &[
            ("fields", "id,title,artist_title,image_id,is_public_domain"),
            ("limit", "50"),
            ("page", &page),
        ],
    )
    .await?;
    let pages = data["pagination"]["total_pages"].as_u64().unwrap_or(0) as u32;
    Ok((aic_pictures(&json!({ "data": public_domain_only(&data) })), pages))
}

/// A listing page's rows narrowed to public-domain works; in-copyright ones never reach the
/// drawer. Rows without pictures drop out downstream, as they do for a search page.
fn public_domain_only(page: &Value) -> Vec<Value> {
    page["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|work| work["is_public_domain"].as_bool().unwrap_or(false))
        .cloned()
        .collect()
}

async fn nasa(subject: &str) -> anyhow::Result<Vec<Found>> {
    Ok(nasa_pictures(&get(NASA, &[("q", subject), ("media_type", "image")]).await?))
}

/// A link someone gave: the picture itself, or a page whose own picture is shown.
async fn link(url: &str, art: &Art) -> anyhow::Result<(String, String)> {
    if let Some(image) = art.cache_picture(url).await {
        return Ok((image, url.into()));
    }
    let base = reqwest::Url::parse(url).context("that isn't a link")?;
    anyhow::ensure!(crate::art::public_https(&base), "the link has to be a public https site");
    let page = plain_http().get(base.clone()).send().await?.error_for_status()?;
    anyhow::ensure!(page.content_length().is_none_or(|n| n < 4 << 20), "that page is too big");
    let html = page.text().await?;
    let picture = page_picture(&html, &base).context("that page doesn't name a picture of its own")?;
    Ok((art.cache_picture(&picture).await.context("couldn't load that page's picture")?, url.into()))
}

/// Find the picture `args` asks for and put it up. `subject` is what to show; `source` picks where
/// to look (see the show_picture tool); `url` is a link the household gave, which wins.
pub async fn show(args: &Value, hub: &Hub, art: Option<&Art>) -> anyhow::Result<Value> {
    let art = art.context("pictures are off ([art] in glassd.toml)")?;
    let subject = args["subject"].as_str().unwrap_or_default().trim();
    let given = args["url"].as_str().unwrap_or_default().trim();
    anyhow::ensure!(subject.chars().count() <= 160, "keep the subject short");
    let (image, caption, credit, source) = if !given.is_empty() {
        let (image, source) = link(given, art).await?;
        (image, subject.to_string(), String::new(), source)
    } else {
        anyhow::ensure!(!subject.is_empty(), "say what to show, or give a link");
        let order: &[&str] = match args["source"].as_str().unwrap_or("auto") {
            "wikipedia" => &["wikipedia"],
            "photo" => &["openverse", "commons"],
            "commons" => &["commons"],
            "art" => &["art", "wikipedia"],
            "space" => &["nasa", "wikipedia"],
            _ => &["wikipedia", "openverse", "commons"],
        };
        let mut tried = 0;
        let mut shown = None;
        let mut why = None;
        'search: for place in order {
            let found = match *place {
                "wikipedia" => wikipedia(subject).await,
                "openverse" => openverse(subject).await,
                "commons" => commons(subject).await,
                "art" => art_institute(subject).await,
                _ => nasa(subject).await,
            };
            let found = match found {
                Ok(found) => found,
                Err(error) => {
                    tracing::info!("picture: {place}: {error:#}");
                    why = Some(error);
                    continue;
                }
            };
            for f in found {
                if tried == TRIES {
                    break 'search;
                }
                tried += 1;
                if let Some(image) = art.cache_picture(&f.url).await {
                    shown = Some((image, f.caption, f.credit, f.source));
                    break 'search;
                }
            }
        }
        match (shown, why) {
            (Some(shown), _) => shown,
            (None, Some(why)) if tried == 0 => return Err(why.context("no picture found for that")),
            _ => anyhow::bail!("no picture found for that"),
        }
    };
    let caption = args["caption"].as_str().map(str::trim).filter(|c| !c.is_empty()).map_or(caption, str::to_string);
    let hold = args["seconds"].as_u64().unwrap_or(HOLD).clamp(5, 3600);
    hub.send(json!({"t":"show", "scene":"picture", "hold":hold, "transient":true,
        "picture":{"image":image, "caption":caption, "credit":credit, "source":source}}));
    Ok(json!({"shown":true, "caption":caption, "credit":credit, "source":source, "seconds":hold}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logo_lead_gives_way_to_the_largest_picture_on_the_page() {
        let lead = json!({"query":{"pages":[{"title":"Neon Genesis Evangelion","thumbnail":{"source":"https://u/logo.png","width":311,"height":114}}]}});
        assert_eq!(lead_thumb(&lead), Some(("https://u/logo.png".into(), 311, 114)));
        let files = json!({"query":{"pages":[
            {"title":"File:Icon.svg","imageinfo":[{"mime":"image/svg+xml","width":2000,"height":2000,"url":"https://u/i.svg"}]},
            {"title":"File:Small.png","imageinfo":[{"mime":"image/png","width":300,"height":120,"url":"https://u/s.png"}]},
            {"title":"File:Shinji.jpg","imageinfo":[{"mime":"image/jpeg","width":300,"height":225,"url":"https://u/a.jpg","thumburl":"https://u/a-t.jpg"}]},
            {"title":"File:Unit01.jpg","imageinfo":[{"mime":"image/jpeg","width":400,"height":300,"url":"https://u/b.jpg"}]}]}});
        assert_eq!(best_page_image(&files).as_deref(), Some("https://u/b.jpg"));
    }

    #[test]
    fn each_source_reads_into_pictures_with_credits() {
        let files = json!({"query":{"pages":[
            {"index":1,"title":"File:Tiny.jpg","imageinfo":[{"mime":"image/jpeg","width":300,"height":200,"url":"https://u/tiny.jpg"}]},
            {"index":2,"title":"File:Eiffel_Tower_at_night.jpg","imageinfo":[{"mime":"image/jpeg","width":4000,"height":6000,
                "url":"https://u/full.jpg","thumburl":"https://u/1600px.jpg","descriptionurl":"https://c/File"}]}]}});
        let c = commons_pictures(&files);
        assert_eq!(
            (c.len(), c[0].url.as_str(), c[0].caption.as_str()),
            (1, "https://u/1600px.jpg", "Eiffel Tower at night")
        );

        let ov = json!({"results":[
            {"title":"Fox","url":"https://f/fox.gif","filetype":"gif","width":2000,"height":1500},
            {"title":"Red fox in snow","url":"https://f/fox.jpg","filetype":"jpg","width":2048,"height":1365,"creator":"Ann","source":"flickr","foreign_landing_url":"https://flickr/p"}]});
        let o = openverse_pictures(&ov);
        assert_eq!(tidy("red_fox (3 of 3).JPG"), "red fox (3 of 3)");
        assert_eq!(tidy("Mt. Hood"), "Mt. Hood");
        assert_eq!((o.len(), o[0].credit.as_str()), (1, "Ann \u{00B7} flickr"));

        let aic = json!({"data":[{"id":16568,"title":"Water Lilies","artist_title":"Claude Monet","image_id":"3c27"},{"id":1,"title":"No image","image_id":null}]});
        let a = aic_pictures(&aic);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].url, "https://www.artic.edu/iiif/2/3c27/full/1686,/0/default.jpg");
        assert_eq!(a[0].credit, "Claude Monet \u{00B7} Art Institute of Chicago");

        let n = json!({"collection":{"items":[{"data":[{"title":"Pillars","nasa_id":"PIA1"}],
            "links":[{"href":"https://n/PIA1/PIA1~thumb.jpg","render":"image"}]}]}});
        assert_eq!(nasa_pictures(&n)[0].url, "https://n/PIA1/PIA1~large.jpg");
    }

    #[tokio::test]
    #[ignore = "uses the Art Institute of Chicago"]
    async fn a_public_domain_page_arrives_paged() {
        let (works, pages) = public_domain_art(7).await.unwrap();
        assert!(!works.is_empty(), "a middle page of the collection has public-domain works");
        assert!(works.iter().all(|w| w.url.starts_with("https://www.artic.edu/iiif/")), "{works:?}");
        assert!(pages > 100, "the listing spans the collection: {pages} pages");
    }

    #[test]
    fn a_collection_page_keeps_only_public_domain_works() {
        let page = json!({"data": [
            {"id": 1, "title": "Water Lilies", "artist_title": "Claude Monet", "image_id": "abc", "is_public_domain": true},
            {"id": 2, "title": "A Modern Thing", "image_id": "def", "is_public_domain": false},
            {"id": 3, "title": "Undated Gift", "is_public_domain": true},
        ]});
        let kept: Vec<u64> = public_domain_only(&page)
            .iter()
            .map(|work| work["id"].as_u64().unwrap())
            .collect();
        assert_eq!(kept, vec![1, 3], "in-copyright rows don't reach the drawer; a pictureless public-domain row does, and drops as it always has");
    }

    #[test]
    fn a_page_names_its_own_picture() {
        let base = reqwest::Url::parse("https://news.example/story/1").unwrap();
        let html = r#"<head><meta name="twitter:image" content="https://cdn.example/tw.jpg"><meta content="x" name="description">
            <meta property="og:image" content="/img/lead.jpg?w=1200&amp;q=80" /></head>"#;
        assert_eq!(page_picture(html, &base).as_deref(), Some("https://news.example/img/lead.jpg?w=1200&q=80"));
        assert_eq!(page_picture("<meta name=\"description\" content=\"x\">", &base), None);
    }

    #[tokio::test]
    #[ignore = "uses Wikipedia, Commons, Openverse, the Art Institute of Chicago and NASA"]
    async fn finds_and_sends_real_pictures() {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let hub = Hub::new();
        let art = Art::new(&crate::config::Config::default().art);
        for (subject, source) in [
            ("Neon Genesis Evangelion", "wikipedia"),
            ("Capybara", "auto"),
            ("red fox in snow", "photo"),
            ("Eiffel Tower at night", "commons"),
            ("Monet water lilies", "art"),
            ("Pillars of Creation", "space"),
        ] {
            let mut feed = hub.subscribe();
            let result = show(&json!({"subject":subject,"source":source}), &hub, Some(&art)).await;
            let result = result.unwrap_or_else(|e| panic!("{subject}: {e:#}"));
            assert_eq!(result["shown"], true, "{subject}");
            let crate::hub::Frame::Text(text) = feed.try_recv().unwrap() else { panic!("expected a picture") };
            let sent: Value = serde_json::from_str(&text).unwrap();
            let file = sent["picture"]["image"]
                .as_str()
                .unwrap()
                .trim_start_matches(crate::art::PATH)
                .split('?')
                .next()
                .unwrap()
                .to_string();
            assert!(art.get(&file).is_some(), "{subject}");
            println!("{subject} ({source}): {} / {}", sent["picture"]["caption"], sent["picture"]["credit"]);
        }
    }
}
