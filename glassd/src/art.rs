//! Pictures for the glass (`[art]` in glassd.toml). The page only ever loads images from glassd,
//! never from elsewhere: glassd fetches a picture from an allowed host, decodes it, shrinks it and
//! re-encodes it as its own JPEG, keeps the latest few in memory and serves them at /art/<id>.jpg.
//! Widgets then point at that path (built-in providers only; senders can't name a URL).

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail};

pub const PATH: &str = "/art/";
/// A user agent for sites other than Wikimedia's (which wants one with a contact link, and which
/// some CDNs, the Art Institute's among them, refuse).
pub const PLAIN_AGENT: &str = "GlassMirror/1.0";

/// A public https site: never a bare address or a .local name.
pub fn public_https(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|d| {
            d.contains('.') && !d.ends_with(".local") && d.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_err()
        })
}
const MAX_BYTES: usize = 5 * 1024 * 1024;
const KEEP: usize = 64;
const SIDE: u32 = 384;
/// A news cover fills half the shelf or more.
const FEED_SIDE: u32 = 720;
/// A picture shown on its own fills the glass (1080 x 1920).
const PICTURE_SIDE: u32 = 1600;

#[derive(Clone)]
pub struct Art {
    allow: Arc<Vec<String>>,
    http: reqwest::Client,
    /// id -> (JPEG, width / height)
    store: Arc<Mutex<(HashMap<String, (Arc<Vec<u8>>, f32)>, VecDeque<String>)>>,
}

impl Art {
    pub fn new(cfg: &crate::config::Art) -> Self {
        Self {
            allow: Arc::new(cfg.allow_hosts.iter().map(|h| h.to_lowercase()).collect()),
            http: reqwest::Client::new(),
            store: Default::default(),
        }
    }

    /// The glassd path for the picture at `url` (fetched and re-encoded once), or None if its host
    /// isn't allowed or it isn't a picture.
    #[cfg_attr(not(any(feature = "eats", feature = "pulse")), allow(dead_code))]
    pub async fn cache(&self, url: &str) -> Option<String> {
        self.cache_with(url, false, None, SIDE).await
    }

    /// A picture the household asked to see, full screen: any public https host (as for a feed),
    /// kept large. Wikimedia's hosts want a descriptive user agent.
    pub async fn cache_picture(&self, url: &str) -> Option<String> {
        let wikimedia = reqwest::Url::parse(url)
            .ok()?
            .host_str()
            .is_some_and(|h| h.ends_with(".wikimedia.org") || h.ends_with(".wikipedia.org"));
        self.cache_with(url, true, Some(if wikimedia { crate::wiki::USER_AGENT } else { PLAIN_AGENT }), PICTURE_SIDE)
            .await
    }

    /// An allowed host's picture, kept larger (a dinner's photo across the shelf).
    #[cfg_attr(not(feature = "eats"), allow(dead_code))]
    pub async fn cache_large(&self, url: &str) -> Option<String> {
        self.cache_with(url, false, None, FEED_SIDE).await
    }

    /// The same for a picture named in the household's own saved feeds (a news story's cover): any
    /// public https host, since a feed's pictures live on whatever CDN the site uses, but never a
    /// bare address or a .local name. Kept larger, for the whole shelf.
    pub async fn cache_feed(&self, url: &str) -> Option<String> {
        self.cache_with(url, true, None, FEED_SIDE).await
    }

    pub async fn cache_wikipedia(&self, url: &str) -> Option<String> {
        let source = reqwest::Url::parse(url).ok()?;
        if source.scheme() != "https"
            || !matches!(source.host_str(), Some("upload.wikimedia.org" | "thumb.wikimedia.org"))
        {
            return None;
        }
        self.cache_with(url, true, Some(crate::wiki::USER_AGENT), FEED_SIDE).await
    }

    async fn cache_with(&self, url: &str, feed: bool, user_agent: Option<&str>, side: u32) -> Option<String> {
        // the same link kept at two sizes is two pictures
        let id = id_for(&format!("{side} {url}"));
        // the path says the picture's shape (?a=width/height), so the page can size its box before it loads
        let path = |aspect: f32| format!("{PATH}{id}.jpg?a={aspect:.2}");
        if let Some((_, aspect)) = self.store.lock().unwrap().0.get(&id) {
            return Some(path(*aspect));
        }
        match self.fetch(url, feed, user_agent, side).await {
            Ok((jpeg, aspect)) => {
                let mut s = self.store.lock().unwrap();
                s.0.insert(id.clone(), (Arc::new(jpeg), aspect));
                s.1.push_back(id.clone());
                while s.1.len() > KEEP {
                    if let Some(old) = s.1.pop_front() {
                        s.0.remove(&old);
                    }
                }
                Some(path(aspect))
            }
            Err(e) => {
                tracing::warn!("art: {url}: {e:#}");
                None
            }
        }
    }

    /// The JPEG for `<id>.jpg`.
    pub fn get(&self, file: &str) -> Option<Arc<Vec<u8>>> {
        let id = file.strip_suffix(".jpg")?;
        self.store.lock().unwrap().0.get(id).map(|(jpeg, _)| jpeg.clone())
    }

    async fn fetch(
        &self,
        url: &str,
        feed: bool,
        user_agent: Option<&str>,
        side: u32,
    ) -> anyhow::Result<(Vec<u8>, f32)> {
        let parsed = reqwest::Url::parse(url).context("not a URL")?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("only http(s) pictures");
        }
        if feed {
            if !public_https(&parsed) {
                bail!("a feed's picture has to be on a public https host");
            }
        } else if !allowed(&self.allow, &parsed) {
            bail!("host not in [art] allow_hosts");
        }
        let mut request = self.http.get(parsed).timeout(Duration::from_secs(10));
        if let Some(user_agent) = user_agent {
            request = request.header(reqwest::header::USER_AGENT, user_agent);
        }
        let resp = request.send().await?.error_for_status()?;
        if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
            bail!("too big");
        }
        let bytes = resp.bytes().await?;
        if bytes.len() > MAX_BYTES {
            bail!("too big");
        }
        reencode(&bytes, side)
    }
}

fn id_for(url: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// A host (with its port, if the allow entry names one) equal to an allowed entry or ending in
/// ".<entry>": `steamstatic.com` allows `shared.akamai.steamstatic.com`.
fn allowed(allow: &[String], url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str().map(str::to_lowercase) else { return false };
    let with_port = url.port().map(|p| format!("{host}:{p}"));
    allow.iter().any(|a| {
        let a = a.as_str();
        host == a || host.ends_with(&format!(".{a}")) || with_port.as_deref() == Some(a)
    })
}

/// Whatever came in, out as glassd's own small JPEG (and its width / height): nothing but pixels
/// reaches the page.
pub(crate) fn reencode(bytes: &[u8], side: u32) -> anyhow::Result<(Vec<u8>, f32)> {
    let img = image::load_from_memory(bytes).context("not a picture")?;
    let img = img.thumbnail(side, side).to_rgb8();
    let aspect = img.width() as f32 / img.height().max(1) as f32;
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&img)?;
    Ok((out.into_inner(), aspect))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_by_suffix_or_with_port() {
        let allow = vec!["steamstatic.com".to_string(), "192.168.1.50:8090".to_string()];
        let ok = |u: &str| allowed(&allow, &reqwest::Url::parse(u).unwrap());
        assert!(ok("https://shared.akamai.steamstatic.com/a.jpg"));
        assert!(ok("http://192.168.1.50:8090/cover.png"));
        assert!(!ok("http://192.168.1.50:9999/cover.png"));
        assert!(!ok("https://evilsteamstatic.com/a.jpg"));
        assert!(!ok("https://tracker.example/pixel.png"));
    }

    #[test]
    fn pictures_come_out_as_small_jpegs_and_junk_is_refused() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(900, 500, image::Rgb([200, 40, 40]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let (jpeg, aspect) = reencode(png.get_ref(), SIDE).unwrap();
        assert!((aspect - 1.80).abs() < 0.01);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (384, 213));
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        assert!(reencode(b"<svg onload=alert(1)>", SIDE).is_err());
    }
}
