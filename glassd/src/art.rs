//! Pictures for the glass (`[art]` in glassd.toml). The page only ever loads images from glassd,
//! never from elsewhere: glassd fetches a picture from an allowed host, decodes it, shrinks it and
//! re-encodes it as its own JPEG, keeps the latest few in memory and serves them at /art/<id>.jpg.
//! Widgets then point at that path (built-in providers only; senders can't name a URL).

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

/// How long a failed URL is left alone after a failure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pause {
    /// A refusal or a link that doesn't name a picture: not going to change between two rotations.
    Lasting,
    /// A network that is down, a timeout, a 429 or a 5xx: it may change in seconds, and the first
    /// boot before the network is up must not lose a widget for an hour.
    Transient,
}

/// Sort a failure by what a retry would cost.
///
/// A status comes from the typed error, never from the text: reqwest writes the URL into its own
/// message, so "410" anywhere in a text match would be chosen by the digits in a CDN path — and news
/// and Steam picture URLs are full of long numeric IDs. Text is matched only for the refusals this
/// file raises itself, which carry no URL at all.
pub(crate) fn pause_for(error: &anyhow::Error) -> Pause {
    if let Some(request) = error.downcast_ref::<reqwest::Error>() {
        return match request.status() {
            Some(status) if matches!(status.as_u16(), 403 | 404 | 410) => Pause::Lasting,
            // any other status, and every build/send failure, is a network question
            _ => Pause::Transient,
        };
    }
    let t = format!("{error:#}").to_lowercase();
    if ["not a picture", "too big"]
        .iter()
        .any(|word| t.contains(word))
    {
        Pause::Lasting
    } else {
        Pause::Transient
    }
}

/// A lasting failure is left for an hour. A transport failure starts at half a minute and doubles
/// with each repeat, up to ten minutes: enough that one dead URL cannot warn every 8-second
/// rotation, short enough that a network coming back is visible in the next minute.
const LASTING_SECS: u64 = 3600;
const TRANSIENT_FIRST_SECS: u64 = 30;
const TRANSIENT_MAX_SECS: u64 = 600;

/// When a URL stops being retried, for how long, and how many times it has already failed.
type PauseState = (Instant, u64, u32);

/// URLs left alone after a failure, keyed by URL *and* user agent: a feed sends no agent where a
/// Wikimedia picture sends the one that host asks for, and one caller's refusal must not silence
/// another caller that would have been served.
#[derive(Default)]
pub(crate) struct Failures {
    paused: Mutex<HashMap<(String, String), PauseState>>,
    /// URL and which policy refused it; log dedupe only, never read by `attempt`
    refusals: Mutex<HashMap<(String, bool), Instant>>,
}

impl Failures {
    /// Run the fetch, unless this URL and caller are still inside a pause. A picture he asked for
    /// now (`asked_for`) never waits on an earlier failure: a picture that is there should show, and
    /// one that isn't costs a single request more than it did before this existed.
    pub(crate) async fn attempt<T>(
        &self,
        url: &str,
        user_agent: Option<&str>,
        asked_for: bool,
        fetch: impl Future<Output = anyhow::Result<T>>,
    ) -> Option<anyhow::Result<T>> {
        let key = (url.to_owned(), user_agent.unwrap_or_default().to_owned());
        {
            // an entry stays after its pause ends so the repeat count survives: a URL that fails all
            // day keeps backing off instead of warning every half minute forever
            let paused = self.paused.lock().unwrap();
            if !asked_for && paused.get(&key).is_some_and(|(until, _, _)| *until > Instant::now()) {
                tracing::debug!("art: {url} left alone until its pause ends");
                return None;
            }
        }
        match fetch.await {
            Ok(value) => {
                self.paused.lock().unwrap().remove(&key);
                Some(Ok(value))
            }
            Err(error) => {
                let mut paused = self.paused.lock().unwrap();
                let now = Instant::now();
                let prior = paused.get(&key).copied();
                let (_, _, repeats) = prior.unwrap_or((now, 0, 0));
                // the caller reports a failure it actually reached the host for; a failure inside an
                // earlier pause is logged at debug only, which is what stops the repeat WARN storm
                // an asked-for fetch reports whatever it learns: it cannot storm
                let first = asked_for || prior.is_none_or(|(until, _, _)| until <= now);
                let secs = match pause_for(&error) {
                    Pause::Lasting => LASTING_SECS,
                    Pause::Transient => {
                        TRANSIENT_FIRST_SECS.saturating_mul(1u64 << repeats.min(5)).min(TRANSIENT_MAX_SECS)
                    }
                };
                if paused.len() > 512 {
                    paused.retain(|_, (until, _, _)| *until > now);
                }
                paused.insert(key, (now + Duration::from_secs(secs), secs, repeats + 1));
                if first {
                    Some(Err(error))
                } else {
                    tracing::debug!("art: {url} failed again: {error:#}");
                    None
                }
            }
        }
    }

    /// A policy refusal — a host outside `allow_hosts`, a feed picture on a private address, a URL
    /// that isn't one. No request was made, so there is nothing to back off; this only keeps the log
    /// honest, so the caller warns once per hour instead of once per eight-second rotation. True when
    /// the caller should log it.
    ///
    /// Deliberately its own map, keyed by the policy that refused rather than by user agent: a
    /// transport pause belongs to the caller that earned it, and a `cache_feed` picture on a public
    /// host must not inherit `cache_large`'s refusal of the same URL. The URL is re-checked on every
    /// call — it costs no request — so an entry never slides and the warning comes back each hour.
    pub(crate) fn refuse(&self, url: &str, feed: bool) -> bool {
        let mut refusals = self.refusals.lock().unwrap();
        let now = Instant::now();
        if refusals.get(&(url.to_owned(), feed)).is_some_and(|until| *until > now) {
            return false;
        }
        if refusals.len() > 512 {
            refusals.retain(|_, until| *until > now);
        }
        refusals.insert((url.to_owned(), feed), now + Duration::from_secs(LASTING_SECS));
        true
    }

    /// How long this URL and caller are paused, for tests.
    #[cfg(test)]
    pub(crate) fn pause(&self, url: &str, user_agent: Option<&str>) -> Option<(u64, u32)> {
        let key = (url.to_owned(), user_agent.unwrap_or_default().to_owned());
        self.paused.lock().unwrap().get(&key).map(|(_, secs, tries)| (*secs, *tries))
    }

    /// Whether this URL and policy is inside its logging pause, for tests.
    #[cfg(test)]
    pub(crate) fn is_refused(&self, url: &str, feed: bool) -> bool {
        self.refusals
            .lock()
            .unwrap()
            .get(&(url.to_owned(), feed))
            .is_some_and(|until| *until > Instant::now())
    }

    #[cfg(test)]
    pub(crate) fn expire_refusal(&self, url: &str, feed: bool) {
        if let Some(until) = self.refusals.lock().unwrap().get_mut(&(url.to_owned(), feed)) {
            *until = Instant::now();
        }
    }

    #[cfg(test)]
    pub(crate) fn expire(&self, url: &str) {
        if let Some((until, _, _)) = self
            .paused
            .lock()
            .unwrap()
            .iter_mut()
            .find(|((u, _), _)| u == url)
            .map(|(_, v)| v)
        {
            *until = Instant::now();
        }
    }
}

#[derive(Clone)]
pub struct Art {
    allow: Arc<Vec<String>>,
    http: reqwest::Client,
    failures: Arc<Failures>,
    /// id -> (JPEG, width / height)
    store: Arc<Mutex<(HashMap<String, (Arc<Vec<u8>>, f32)>, VecDeque<String>)>>,
}

impl Art {
    pub fn new(cfg: &crate::config::Art) -> Self {
        Self {
            allow: Arc::new(cfg.allow_hosts.iter().map(|h| h.to_lowercase()).collect()),
            http: reqwest::Client::new(),
            failures: Default::default(),
            store: Default::default(),
        }
    }

    /// The glassd path for the picture at `url` (fetched and re-encoded once), or None if its host
    /// isn't allowed or it isn't a picture.
    #[cfg_attr(not(any(feature = "eats", feature = "pulse")), allow(dead_code))]
    pub async fn cache(&self, url: &str) -> Option<String> {
        // a thumbnail on a shelf card that rotates by itself, so it waits out a pause
        self.cache_with(url, false, None, SIDE, false).await
    }

    /// The same thumbnail fetched because he asked right now (the week's dinners on the pad): a
    /// picture that came back last time should come back now, pause or not.
    #[cfg_attr(not(feature = "eats"), allow(dead_code))]
    pub async fn cache_asked(&self, url: &str) -> Option<String> {
        self.cache_with(url, false, None, SIDE, true).await
    }

    /// A picture the household asked to see, full screen: any public https host (as for a feed),
    /// kept large. Wikimedia's hosts want a descriptive user agent.
    pub async fn cache_picture(&self, url: &str) -> Option<String> {
        let wikimedia = reqwest::Url::parse(url)
            .ok()?
            .host_str()
            .is_some_and(|h| h.ends_with(".wikimedia.org") || h.ends_with(".wikipedia.org"));
        self.cache_with(
            url,
            true,
            Some(if wikimedia { crate::wiki::USER_AGENT } else { PLAIN_AGENT }),
            PICTURE_SIDE,
            true,
        )
            .await
    }

    /// An allowed host's picture, kept larger (a dinner's photo across the shelf).
    #[cfg_attr(not(feature = "eats"), allow(dead_code))]
    pub async fn cache_large(&self, url: &str) -> Option<String> {
        // what's for dinner, asked for now: the photo is fetched even inside a pause
        self.cache_with(url, false, None, FEED_SIDE, true).await
    }

    /// The same for a picture named in the household's own saved feeds (a news story's cover): any
    /// public https host, since a feed's pictures live on whatever CDN the site uses, but never a
    /// bare address or a .local name. Kept larger, for the whole shelf.
    pub async fn cache_feed(&self, url: &str) -> Option<String> {
        self.cache_with(url, true, None, FEED_SIDE, false).await
    }

    pub async fn cache_wikipedia(&self, url: &str) -> Option<String> {
        let source = reqwest::Url::parse(url).ok()?;
        if source.scheme() != "https"
            || !matches!(source.host_str(), Some("upload.wikimedia.org" | "thumb.wikimedia.org"))
        {
            return None;
        }
        self.cache_with(url, true, Some(crate::wiki::USER_AGENT), FEED_SIDE, true).await
    }

    async fn cache_with(
        &self,
        url: &str,
        feed: bool,
        user_agent: Option<&str>,
        side: u32,
        asked_for: bool,
    ) -> Option<String> {
        // A local policy refusal must not suppress a different caller allowed to fetch this URL, and
        // it still has to reach the log the way it did before: silently refusing is how a mistyped
        // allow_hosts entry costs the dinner photos with nothing to show for it.
        let refusal = match reqwest::Url::parse(url) {
            Err(_) => Some("not a URL"),
            Ok(parsed) => {
                if !matches!(parsed.scheme(), "http" | "https") {
                    Some("only http(s) pictures")
                } else if feed && !public_https(&parsed) {
                    Some("a feed's picture has to be on a public https host")
                } else if !feed && !allowed(&self.allow, &parsed) {
                    Some("host not in [art] allow_hosts")
                } else {
                    None
                }
            }
        };
        let Some(parsed) = reqwest::Url::parse(url).ok() else {
            if self.failures.refuse(url, feed) {
                tracing::warn!("art: {url}: not a URL");
            }
            return None;
        };
        if let Some(reason) = refusal {
            if self.failures.refuse(url, feed) {
                tracing::warn!("art: {url}: {reason}");
            }
            return None;
        }
        // the same link kept at two sizes is two pictures
        let id = id_for(&format!("{side} {url}"));
        // the path says the picture's shape (?a=width/height), so the page can size its box before it loads
        let path = |aspect: f32| format!("{PATH}{id}.jpg?a={aspect:.2}");
        if let Some((_, aspect)) = self.store.lock().unwrap().0.get(&id) {
            return Some(path(*aspect));
        }
        match self
            .failures
            .attempt(url, user_agent, asked_for, self.fetch(parsed, user_agent, side))
            .await?
        {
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

    async fn fetch(&self, parsed: reqwest::Url, user_agent: Option<&str>, side: u32) -> anyhow::Result<(Vec<u8>, f32)> {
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

    #[tokio::test]
    async fn a_refused_url_is_left_alone_for_an_hour() {
        let failures = Failures::default();
        let url = "https://example.org/a.jpg";
        let refused = status_error("403 Forbidden").await;
        assert!(failures.attempt::<()>(url, None, false, async { Err(refused) }).await.unwrap().is_err());
        assert_eq!(failures.pause(url, None), Some((3600, 1)));
        assert!(failures.attempt::<()>(url, None, false, async { panic!("retried too soon") }).await.is_none());
        // another URL is unaffected
        assert!(failures.attempt("https://example.org/b.jpg", None, false, async { Ok(()) }).await.unwrap().is_ok());
        failures.expire(url);
        assert!(failures.attempt(url, None, false, async { Ok(()) }).await.unwrap().is_ok());
        assert_eq!(failures.pause(url, None), None, "a success clears the pause");
    }

    #[tokio::test]
    async fn a_network_failure_comes_back_quickly_and_doubles() {
        let failures = Failures::default();
        let url = "https://example.org/c.jpg";
        assert!(failures.attempt::<()>(url, None, false, async { bail!("operation timed out") }).await.unwrap().is_err());
        assert_eq!(failures.pause(url, None), Some((30, 1)));
        assert!(failures.attempt::<()>(url, None, false, async { bail!("operation timed out") }).await.is_none());
        // the repeat is silent, so one dead URL cannot warn every rotation
        assert_eq!(failures.pause(url, None).unwrap().1, 1, "a skipped attempt never reached the host");
        failures.expire(url);
        assert!(failures.attempt::<()>(url, None, false, async { bail!("operation timed out") }).await.unwrap().is_err());
        assert_eq!(failures.pause(url, None).unwrap().0, 60);
        failures.expire(url);
        assert!(failures.attempt::<()>(url, None, false, async { bail!("operation timed out") }).await.unwrap().is_err());
        assert_eq!(failures.pause(url, None).unwrap().0, 120);
    }

    #[tokio::test]
    async fn a_pause_belongs_to_the_caller_that_earned_it() {
        let failures = Failures::default();
        let url = "https://upload.example/w.jpg";
        // a feed sends no user agent; Wikimedia wants the descriptive one (see the comment in fetch)
        let refused = status_error("403 Forbidden").await;
        assert!(failures.attempt::<()>(url, None, false, async { Err(refused) }).await.unwrap().is_err());
        assert!(failures.attempt(url, Some("glass-mirror/1"), false, async { Ok(()) }).await.unwrap().is_ok());
        assert_eq!(failures.pause(url, None).unwrap().1, 1, "the feed caller is still paused");
        assert_eq!(failures.pause(url, Some("glass-mirror/1")), None, "the picture caller is not");
    }

    #[tokio::test]
    async fn a_picture_he_asks_for_never_waits_on_a_pause() {
        let failures = Failures::default();
        let url = "https://example.org/d.jpg";
        let refused = status_error("403 Forbidden").await;
        assert!(failures.attempt::<()>(url, None, false, async { Err(refused) }).await.unwrap().is_err());
        // "show me a picture of Saturn" during the pause: the fetch runs and the answer is the truth
        assert!(failures.attempt(url, None, true, async { Ok(()) }).await.unwrap().is_ok());
    }

    // a real reqwest error, at a URL whose path contains 410: a text match would read the CDN's
    // numeric id as a Gone and leave a dead network paused for an hour
    async fn status_error(status: &'static str) -> anyhow::Error {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let _ = tokio::io::AsyncWriteExt::write_all(
                &mut socket,
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes(),
            )
            .await;
            let _ = tokio::io::AsyncWriteExt::shutdown(&mut socket).await;
        });
        let url = format!("http://{addr}/410.jpg");
        let error = reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .expect_err("a status error");
        server.await.unwrap();
        anyhow::Error::from(error)
    }

    #[tokio::test]
    async fn the_pause_comes_from_the_status_not_from_digits_in_the_url() {
        assert_eq!(pause_for(&status_error("503 Service Unavailable").await), Pause::Transient);
        assert_eq!(pause_for(&status_error("403 Forbidden").await), Pause::Lasting);
    }

    #[test]
    fn a_refusal_and_a_dead_network_are_sorted_apart() {
        // the only failures `fetch` still raises itself; a policy refusal never gets here
        for text in ["not a picture: Gif is not supported", "too big"] {
            let error = anyhow::anyhow!(text);
            assert_eq!(pause_for(&error), Pause::Lasting, "{text}");
        }
        for text in ["operation timed out", "connection closed", "error sending request", "the http port is not served", "a protocol was not supported"] {
            let error = anyhow::anyhow!(text);
            assert_eq!(pause_for(&error), Pause::Transient, "{text}");
        }
    }

    #[tokio::test]
    async fn a_host_outside_the_allow_list_is_refused_and_remembered() {
        let art = Art::new(&crate::config::Art {
            allow_hosts: vec!["steamstatic.com".to_string()],
        });
        let url = "https://cdn.example.org/dinner.jpg";
        assert_eq!(art.cache(url).await, None);
        assert!(art.failures.is_refused(url, false), "the refusal is remembered");
        // and it is not mistaken for a transport pause, which another caller would have to wait out
        assert_eq!(art.failures.pause(url, None), None);
        // the host list is not a failure a retry can fix, so an asked-for thumbnail is refused too
        assert_eq!(art.cache_asked(url).await, None);
        // a host on the list is not refused: it goes on to the fetch
        let ok = reqwest::Url::parse("https://shared.akamai.steamstatic.com/x.jpg").unwrap();
        assert!(allowed(&art.allow, &ok));
        assert_eq!(art.failures.pause("https://shared.akamai.steamstatic.com/x.jpg", None), None);
    }

    #[test]
    fn a_refusal_warns_once_an_hour_even_while_the_calls_keep_coming() {
        let failures = Failures::default();
        let url = "https://cdn.example.org/x.jpg";
        assert!(failures.refuse(url, false), "the first refusal is the one the caller logs");
        assert!(!failures.refuse(url, false), "the same refusal on the next rotation is quiet");
        // the entry doesn't slide, so Pulse polling every five minutes can't keep it silent forever
        failures.expire_refusal(url, false);
        assert!(failures.refuse(url, false), "the warning comes back the next hour");
        // the policy that refused is part of the refusal: a feed may load a public host that the
        // allow-list caller was refused
        let shared = "https://recipe.example/p.jpg";
        assert!(failures.refuse(shared, false), "the dinner photo is refused");
        assert!(failures.refuse(shared, true), "the shelf's cover of the same picture is refused on its own");
    }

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
