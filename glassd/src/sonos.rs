//! What the house's Sonos speakers are playing, for the now-playing widget, and the controls
//! worth having by voice (start, pause, play, skip, volume). Sonos speakers answer UPnP
//! SOAP calls on port 1400 on the LAN, with no account or key; speakers are found by SSDP
//! (or listed in [sonos] speakers when multicast doesn't get through). Starting music is the
//! one thing the old SOAP doors no longer answer, so it rides the speakers' local Control
//! API (their app protocol on the LAN, `wss://player:1443/websocket/api`, still no account).
//!
//! Speakers play in groups, and the group's coordinator holds what's playing, so everything
//! here talks to coordinators. The main widget shows one group, with its cover: the mirror's own
//! room when it's playing, otherwise whichever group is (staying with the one shown while it keeps
//! playing). Every other group playing gets a small card of its own, so the whole house shows.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite;

use crate::config;
use crate::widgets::Widgets;

const SOURCE: &str = "sonos";
const ID: &str = "now";
/// The widget's id, for configure_widget and the page.
pub const WIDGET: &str = "sender/sonos/now";
/// The widget outlives a missed poll or two, but not a glassd that went away.
const TTL: u64 = 600;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The coordinator's room name: what the Sonos app calls the group, less "+ 2".
    pub name: String,
    /// Every visible room in the group, coordinator first.
    pub rooms: Vec<String>,
    pub ip: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: Option<String>,
    /// The cover, where the speaker says it is (often on the speaker itself).
    pub art: Option<String>,
}

/// What a bare "start the music" plays when [sonos] favorite names nothing: the first
/// playlist favorite, which is the top Spotify playlist in the household's own order.
#[derive(Debug, Clone, PartialEq)]
pub struct Favorite {
    pub id: String,
    pub name: String,
    pub service: String,
    pub kind: String,
}

/// Words of a favorite's name: lowercased, non-alphanumeric dropped.
fn name_words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Whether a reading fits a favorite's name: exactly, or the reading's words all in it, or
/// (only when the favorite's name runs to two words or more) its words all in the reading. A
/// one-word favorite must be said exactly, so "christmas music" never starts a favorite called
/// "Music" and "rap" never starts "Trap Hits".
fn name_fits(want: &[String], fav: &[String]) -> bool {
    !want.is_empty()
        && !fav.is_empty()
        && (want == fav
            || want.iter().all(|w| fav.contains(w))
            || (fav.len() >= 2 && fav.iter().all(|w| want.contains(w))))
}

fn fav_list(favs: &[&Favorite]) -> String {
    favs.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// Pick the favorite a request means: the name as said, exactly first then a reading of it —
/// an exact favorite wins even when it also sits inside another favorite's name ("Chill" beats
/// the "Chill" of "Chill Mix"). The bare ask takes the household's named default, else the
/// first Spotify playlist, else the first favorite. Err is what to read back instead of
/// starting: an ambiguous reading is never guessed — he hears the candidates and says one.
fn pick_favorite<'a>(favs: &'a [Favorite], want: Option<&str>, default: &str) -> Result<Option<&'a Favorite>, String> {
    let choose = |ask: &str| -> Result<Option<&'a Favorite>, String> {
        let want = name_words(ask);
        if let Some(exact) = favs.iter().find(|f| name_words(&f.name) == want) {
            return Ok(Some(exact));
        }
        let fits: Vec<&Favorite> = favs.iter().filter(|f| name_fits(&want, &name_words(&f.name))).collect();
        match fits.as_slice() {
            [] => Err(format!("no favorite called {ask}")),
            [one] => Ok(Some(one)),
            many => Err(format!("more than one favorite fits {ask}: {}", fav_list(many))),
        }
    };
    if let Some(want) = want.filter(|w| !w.trim().is_empty()) {
        return choose(want);
    }
    if !default.is_empty() {
        match choose(default) {
            Ok(Some(one)) => return Ok(Some(one)),
            Err(why) if why.starts_with("more than one") => return Err(why),
            _ => {}
        }
    }
    Ok(favs.iter().find(|f| f.service.eq_ignore_ascii_case("spotify") && f.kind == "PLAYLIST").or(favs.first()))
}

/// The Control API group a UPnP group means: the Control API names a group after its
/// coordinator and appends "+ N", the UPnP topology's name is that same coordinator.
fn pick_group(groups: &Value, name: &str) -> Option<String> {
    let want = name.to_lowercase();
    let has = |g: &Value| {
        g.get("name").and_then(Value::as_str).is_some_and(|n| {
            let n = n.to_lowercase();
            n == want || n.starts_with(&format!("{want} +"))
        })
    };
    let list = groups.get("groups")?.as_array()?;
    list.iter().find(|g| has(g)).and_then(|g| g.get("id")?.as_str().map(str::to_string))
}

/// The house's favorites and where the target group lives in the Control API's map, read on
/// one socket, which `loadFavorite` then uses. The household id comes back on the reply even
/// when the first call is refused for want of it.
async fn control_open(ip: &str, room: &str) -> anyhow::Result<(Control, Vec<Favorite>, String, String)> {
    let mut ws = control(ip).await?;
    let (head, _) = ws.call("groups:1", "getGroups", json!({}), None, None).await?;
    let hh = head
        .get("householdId")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("the speaker gave no household"))?
        .to_string();
    let (head, list) = ws.call("groups:1", "getGroups", json!({}), None, Some(&hh)).await?;
    refused(&head, "the speaker refused to list groups")?;
    let gid = pick_group(&list, room).ok_or_else(|| anyhow::anyhow!("the group is not in the Control API's map"))?;
    let (head, favs) = ws.call("favorites:1", "getFavorites", json!({}), None, Some(&hh)).await?;
    refused(&head, "the speaker refused to list favorites")?;
    let items = favs.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = Vec::new();
    for it in items {
        let (Some(id), Some(name)) = (it.get("id").and_then(Value::as_str), it.get("name").and_then(Value::as_str))
        else {
            continue;
        };
        out.push(Favorite {
            id: id.to_string(),
            name: name.to_string(),
            service: it.get("service").and_then(|s| s.get("name")).and_then(Value::as_str).unwrap_or("").to_string(),
            kind: it.get("resource").and_then(|r| r.get("type")).and_then(Value::as_str).unwrap_or("").to_string(),
        });
    }
    Ok((ws, out, gid, hh))
}

/// A Control API reply whose header says success:false is a refusal, not an empty list.
fn refused(head: &Value, fallback: &str) -> anyhow::Result<()> {
    if head.get("success").and_then(Value::as_bool) == Some(false) {
        let why = head.get("reason").and_then(Value::as_str).unwrap_or(fallback);
        anyhow::bail!("{why}");
    }
    Ok(())
}

/// Start a favorite playing in a room: the speaker resolves the music service itself, so this
/// needs no account or key of ours. `room` is the group's own name (its coordinator's room).
/// Returns what it started, for the spoken reply, and caches the favorites it listed on the way
/// for the speech vocabulary.
async fn start_favorite(
    ip: &str,
    room: &str,
    want: Option<&str>,
    default: &str,
    cache: &Mutex<Vec<Favorite>>,
) -> anyhow::Result<String> {
    let (mut ws, favs, gid, hh) = control_open(ip, room).await?;
    *cache.lock().unwrap() = favs.clone();
    if favs.is_empty() {
        anyhow::bail!("the Sonos has no favorites to start");
    }
    let pick = match pick_favorite(&favs, want, default) {
        Ok(Some(p)) => p,
        Ok(None) => anyhow::bail!("nothing to start"),
        // an ambiguous reading already came back with its candidates; only a name that fit
        // nothing gets the wider list, and it is honest about being a list of some
        Err(why) if why.starts_with("more than one") => anyhow::bail!("{why}"),
        Err(why) => {
            let list: Vec<&str> = favs.iter().take(6).map(|f| f.name.as_str()).collect();
            anyhow::bail!("{why}; some of the favorites are {}", list.join(", "));
        }
    };
    // playOnCompletion is what makes a stopped room play, not just load: verified against the
    // speakers themselves (without the flag the transport stays STOPPED after a successful load).
    let (head, body) = ws
        .call(
            "favorites:1",
            "loadFavorite",
            json!({"favoriteId": pick.id, "playOnCompletion": true}),
            Some(&gid),
            Some(&hh),
        )
        .await?;
    if !head.get("success").and_then(Value::as_bool).unwrap_or(false) {
        let why = body.get("reason").and_then(Value::as_str).unwrap_or("the speaker refused");
        anyhow::bail!("{why}");
    }
    Ok(if pick.service.is_empty() { pick.name.clone() } else { format!("{} from {}", pick.name, pick.service) })
}

/// One call to a player's local Control API: its cloud app protocol, served on the LAN over a
/// WebSocket with no key or account (the community's standing sample key, no Origin header,
/// which a browser would add and a 403 follows). Frames are JSON arrays of [header, body].
async fn control(ip: &str) -> anyhow::Result<Control> {
    let url = format!("wss://{ip}:1443/websocket/api");
    let mut request = tungstenite::client::IntoClientRequest::into_client_request(url.as_str())?;
    let headers = request.headers_mut();
    headers.insert("X-Sonos-Api-Key", tungstenite::http::HeaderValue::from_static(SONOS_KEY));
    headers.insert("Sec-WebSocket-Protocol", tungstenite::http::HeaderValue::from_static("v1.api.smartspeaker.audio"));
    let config = std::sync::Arc::new(rustls_client_config());
    let (sock, _) = tokio::time::timeout(
        Duration::from_secs(4),
        tokio_tungstenite::connect_async_tls_with_config(
            request,
            None,
            false,
            Some(tokio_tungstenite::Connector::Rustls(config)),
        ),
    )
    .await
    .context("reaching the Sonos Control API")?
    .context("opening the Sonos Control API socket")?;
    Ok(Control { sock, next: 0 })
}

/// The players sign their own certificates (per device, about six months), so a socket to a
/// speaker has no chain to check against. A LAN already concedes anyone on it; this connects to
/// the address the speaker list chose, which is the boundary that matters here.
fn rustls_client_config() -> rustls::ClientConfig {
    #[derive(Debug)]
    struct AnyCert;
    impl rustls::client::danger::ServerCertVerifier for AnyCert {
        fn verify_server_cert(
            &self,
            _end: &rustls::pki_types::CertificateDer,
            _chain: &[rustls::pki_types::CertificateDer],
            _name: &rustls::pki_types::ServerName,
            _ocsp: &[u8],
            _now: rustls::pki_types::UnixTime,
        ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _msg: &[u8],
            _cert: &rustls::pki_types::CertificateDer,
            _sig: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _msg: &[u8],
            _cert: &rustls::pki_types::CertificateDer,
            _sig: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            use rustls::SignatureScheme::*;
            // TLS 1.3 forbids PKCS#1 in the handshake, so offer RSA-PSS beside the rest
            vec![
                RSA_PKCS1_SHA256,
                RSA_PKCS1_SHA384,
                RSA_PKCS1_SHA512,
                RSA_PSS_SHA256,
                RSA_PSS_SHA384,
                RSA_PSS_SHA512,
                ECDSA_NISTP256_SHA256,
                ED25519,
            ]
        }
    }
    rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(AnyCert))
        .with_no_client_auth()
}

const SONOS_KEY: &str = "123e4567-e89b-12d3-a456-426655440000";

struct Control {
    sock: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    next: u32,
}

impl Control {
    /// Send one command and wait for its reply, stepping over the events that arrive first.
    async fn call(
        &mut self,
        namespace: &str,
        command: &str,
        body: serde_json::Value,
        group: Option<&str>,
        household: Option<&str>,
    ) -> anyhow::Result<(serde_json::Value, serde_json::Value)> {
        use futures_util::{SinkExt, StreamExt};
        self.next += 1;
        let cid = self.next.to_string();
        let mut head = json!({"cmdId": cid, "commandType": "command", "namespace": namespace, "command": command});
        if let Some(g) = group {
            head["groupId"] = json!(g);
        }
        if let Some(h) = household {
            head["householdId"] = json!(h);
        }
        self.sock
            .send(tungstenite::Message::Text(json!([head, body]).to_string().into()))
            .await
            .context("sending to the Sonos Control API")?;
        loop {
            let text = match tokio::time::timeout(Duration::from_secs(5), self.sock.next()).await {
                Err(_) => anyhow::bail!("the Sonos Control API went quiet"),
                Ok(None) => anyhow::bail!("the Sonos Control API closed"),
                Ok(Some(Err(e))) => return Err(e).context("the Sonos Control API socket"),
                Ok(Some(Ok(tungstenite::Message::Text(t)))) => t,
                Ok(Some(Ok(_))) => continue,
            };
            let Ok(frames) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else { continue };
            let Some(head) = frames.first() else { continue };
            if head.get("cmdId").and_then(Value::as_str) == Some(cid.as_str()) {
                return Ok((head.clone(), frames.get(1).cloned().unwrap_or(serde_json::Value::Null)));
            }
        }
    }
}

#[derive(Default)]
struct State {
    groups: Vec<Group>,
    /// The group on the widget and what it's playing.
    shown: Option<(String, Track)>,
    /// When the widget was last written, to renew its TTL.
    written_ms: u64,
    /// The other groups' cards: widget id -> (label, track, when written).
    others: HashMap<String, (String, Track, u64)>,
}

/// The house's Sonos system, shared by the poller and the voice tools. Empty (no speakers
/// found, or turned off) is fine: the tools then say there's no Sonos.
#[derive(Clone, Default)]
pub struct Sonos {
    room: String,
    /// The favorite a bare "start the music" plays, when the house has named one.
    favorite: String,
    state: Arc<Mutex<State>>,
    /// Last favorites list seen, for the speech vocabulary (a start refreshes it).
    favorites: Arc<Mutex<Vec<Favorite>>>,
}

impl Sonos {
    pub fn new(cfg: &config::Sonos) -> Self {
        Self {
            room: cfg.room.clone(),
            favorite: cfg.favorite.clone(),
            state: Default::default(),
            favorites: Default::default(),
        }
    }

    /// Favorite names for the speech vocabulary, so Whisper is primed to hear them. A cached
    /// snapshot, no network: vocabulary hooks also run in places with no runtime.
    pub fn favorite_entries(&self) -> Vec<crate::vocabulary::Entry> {
        self.favorites
            .lock()
            .unwrap()
            .iter()
            .map(|f| crate::vocabulary::Entry {
                id: f.id.clone(),
                name: f.name.clone(),
                aliases: Vec::new(),
                pronunciation: None,
            })
            .collect()
    }

    /// List the favorites once, for the speech vocabulary. Needs a found speaker, so the run
    /// loop calls it after the first successful topology rather than before discovery.
    async fn refresh_favorites(&self) -> anyhow::Result<usize> {
        let group = self.target(None).map_err(anyhow::Error::msg)?;
        let (_, favs, _, _) = control_open(&group.ip, &group.name).await?;
        let n = favs.len();
        *self.favorites.lock().unwrap() = favs;
        Ok(n)
    }

    fn groups(&self) -> Vec<Group> {
        self.state.lock().unwrap().groups.clone()
    }

    /// The group a request means: the room named (any room in a group), else the one on the
    /// widget, else the mirror's room, else the only group there is.
    fn target(&self, room: Option<&str>) -> Result<Group, String> {
        let groups = self.groups();
        if groups.is_empty() {
            return Err("no Sonos speakers found".into());
        }
        let find = |name: &str| {
            let name = name.trim().to_lowercase();
            let name = name.strip_prefix("the ").unwrap_or(&name).to_string();
            groups.iter().find(|g| g.rooms.iter().any(|r| r.to_lowercase() == name)).cloned()
        };
        if let Some(room) = room.filter(|r| !r.trim().is_empty()) {
            return find(room).ok_or_else(|| {
                let rooms: Vec<&str> = groups.iter().flat_map(|g| g.rooms.iter().map(String::as_str)).collect();
                format!("no Sonos room called {room}; the rooms are {}", rooms.join(", "))
            });
        }
        let shown = self.state.lock().unwrap().shown.as_ref().map(|(name, _)| name.clone());
        shown
            .and_then(|s| find(&s))
            .or_else(|| find(&self.room))
            .or_else(|| (groups.len() == 1).then(|| groups[0].clone()))
            .ok_or_else(|| "which room? nothing is playing, and no [sonos] room is set".into())
    }

    /// Where a bare start belongs: the mirror's own room first. The widget-first order of
    /// `target` suits pause and skip — music that plays — but starting fresh must not overwrite
    /// another room's music just because it shows on the widget while the mirror's room is dry.
    fn start_target(&self) -> Result<Group, String> {
        let groups = self.groups();
        let find = |name: &str| {
            let name = name.trim().to_lowercase();
            let name = name.strip_prefix("the ").unwrap_or(&name).to_string();
            groups.iter().find(|g| g.rooms.iter().any(|r| r.to_lowercase() == name)).cloned()
        };
        let shown = self.state.lock().unwrap().shown.as_ref().map(|(n, _)| n.clone());
        find(&self.room)
            .or_else(|| shown.as_deref().and_then(find))
            .or_else(|| (groups.len() == 1).then(|| groups[0].clone()))
            .ok_or_else(|| "which room? say where the music should start".into())
    }

    fn art_url(&self, card: Option<&str>) -> Option<String> {
        let state = self.state.lock().unwrap();
        let track = match card {
            None => &state.shown.as_ref()?.1,
            Some(id) => &state.others.get(id)?.1,
        };
        track.art.clone()
    }

    /// The cover for the requested Sonos card, or the featured card by default.
    pub async fn art(&self, card: Option<&str>) -> Option<(Vec<u8>, String)> {
        let url = self.art_url(card)?;
        let response = client().get(&url).send().await.ok()?.error_for_status().ok()?;
        let kind = response.headers().get(reqwest::header::CONTENT_TYPE)?.to_str().ok()?.to_string();
        if !kind.starts_with("image/") {
            return None;
        }
        Some((response.bytes().await.ok()?.to_vec(), kind))
    }

    /// What the voice tool does: `now` (what's playing), pause, play, next, previous,
    /// volume_up, volume_down, volume (with `level` 0 to 100), or start (optionally naming a
    /// favorite, which starts music on a room that holds nothing). Spoken as-is by rules.
    pub async fn act(&self, action: &str, room: Option<&str>, level: Option<f64>, name: Option<&str>) -> String {
        if action == "now" && room.is_none() {
            return self.now_playing().await;
        }
        if action == "start" {
            let group = match room.filter(|r| !r.trim().is_empty()) {
                Some(r) => self.target(Some(r)),
                None => self.start_target(),
            };
            let group = match group {
                Ok(g) => g,
                Err(e) => return format!("error: {e}"),
            };
            return match start_favorite(&group.ip, &group.name, name, &self.favorite, &self.favorites).await {
                Ok(what) => format!("Starting {what} in {}.", group.rooms[0]),
                Err(e) => format!("error: {e}"),
            };
        }
        let group = match self.target(room) {
            Ok(g) => g,
            Err(e) => return format!("error: {e}"),
        };
        let ip = group.ip.as_str();
        let result = match action {
            "now" => match track(ip).await {
                Ok(Some(t)) => return format!("{} is playing {}.", group.name, t.spoken()),
                Ok(None) => return format!("Nothing's playing in {}.", group.name),
                Err(e) => Err(e),
            },
            "pause" => av(ip, "Pause", "").await.map(|_| format!("Paused {}.", group.name)),
            "play" => av(ip, "Play", "<Speed>1</Speed>").await.map(|_| format!("Playing in {}.", group.name)),
            "next" => av(ip, "Next", "").await.map(|_| "Skipped.".into()),
            "previous" => av(ip, "Previous", "").await.map(|_| "Back one.".into()),
            "volume_up" | "volume_down" => {
                let step = if action == "volume_up" { 8 } else { -8 };
                let body = format!("<InstanceID>0</InstanceID><Adjustment>{step}</Adjustment>");
                soap(ip, GROUP_VOLUME, "GroupRenderingControl", "SetRelativeGroupVolume", &body).await.map(|r| {
                    format!(
                        "{} is at {}.",
                        group.name,
                        between(&r, "<NewVolume>", "</NewVolume>").unwrap_or("a new volume")
                    )
                })
            }
            "volume" => {
                let Some(level) = level.filter(|l| l.is_finite()) else {
                    return "error: volume needs a level from 0 to 100".into();
                };
                let level = level.clamp(0.0, 100.0).round();
                let body = format!("<InstanceID>0</InstanceID><DesiredVolume>{level}</DesiredVolume>");
                soap(ip, GROUP_VOLUME, "GroupRenderingControl", "SetGroupVolume", &body)
                    .await
                    .map(|_| format!("{} is at {level}.", group.name))
            }
            _ => {
                return "error: action must be now, pause, play, start, next, previous, volume_up, volume_down or volume"
                    .into();
            }
        };
        match result {
            // the widget catches up on the next poll
            Ok(said) => said,
            // "transition not available": skipping on a radio station, or pausing what's stopped
            Err(e) if format!("{e:#}").contains("701") => {
                format!("{} can't do that with what it's playing.", group.name)
            }
            Err(e) => format!("error: Sonos in {} didn't answer ({e:#})", group.name),
        }
    }

    /// Everything playing in the house.
    async fn now_playing(&self) -> String {
        let groups = self.groups();
        if groups.is_empty() {
            return "error: no Sonos speakers found".into();
        }
        let mut playing = Vec::new();
        for g in &groups {
            if let Ok(Some(t)) = track(&g.ip).await {
                playing.push(format!("{} is playing {}", g.name, t.spoken()));
            }
        }
        match playing.len() {
            0 => "Nothing's playing on the Sonos.".into(),
            _ => playing.join(", and ") + ".",
        }
    }
}

impl Track {
    fn spoken(&self) -> String {
        match &self.artist {
            Some(a) => format!("{} by {a}", self.title),
            None => self.title.clone(),
        }
    }
}

/// The TV's audio through a speaker is not music. Patrick's rule (issue #34): the glass never
/// shows the TV as a Sonos source, so groups on that input are skipped wherever the house's
/// playing is gathered (the widget's cards and the spoken "what's playing").
fn is_tv_input(uri: &str) -> bool {
    uri.starts_with("x-sonos-htastream:")
}

/// Keeps the speaker list and the widget current: what's playing every few seconds, the
/// groups every minute, a fresh search for speakers every ten.
pub async fn run(cfg: config::Sonos, sonos: Sonos, widgets: Widgets) {
    if !cfg.enabled {
        return;
    }
    // widgets left by a glassd that stopped while music played
    for w in widgets.list(SOURCE) {
        widgets.delete(SOURCE, &w.id);
    }
    let mut speakers: Vec<String> = cfg.speakers.clone();
    let mut tick = 0u64;
    let mut warned = false;
    let mut vocab = false;
    loop {
        // search again every ten minutes, and on every poll until something answers
        let search = cfg.speakers.is_empty() && (tick.is_multiple_of(120) || speakers.is_empty());
        if search {
            match discover().await {
                Ok(found) if !found.is_empty() => speakers = found,
                Ok(_) => {}
                Err(e) => tracing::debug!("sonos discovery: {e:#}"),
            }
        }
        if tick.is_multiple_of(12) || (search && sonos.state.lock().unwrap().groups.is_empty()) {
            match topology(&speakers).await {
                Ok(groups) => {
                    if sonos.state.lock().unwrap().groups.is_empty() || warned {
                        tracing::info!(
                            "sonos: {} groups ({})",
                            groups.len(),
                            groups.iter().map(|g| g.rooms.join(" + ")).collect::<Vec<_>>().join(", ")
                        );
                    }
                    sonos.state.lock().unwrap().groups = groups;
                    warned = false;
                }
                // the first search often misses while glassd is starting up
                Err(e) if !warned && tick > 0 => {
                    tracing::warn!("sonos: {e:#}; still looking");
                    warned = true;
                }
                Err(_) => {}
            }
        }
        // the favorites are speech vocabulary before anyone asks to start one: fetch them once
        // the speakers are known, on a socket of its own so a slow Control API never holds up
        // the now-playing poll
        if !vocab && !sonos.state.lock().unwrap().groups.is_empty() {
            vocab = true;
            let s = sonos.clone();
            tokio::spawn(async move {
                for _ in 0..5 {
                    match s.refresh_favorites().await {
                        Ok(n) => {
                            tracing::debug!("sonos: {n} favorites for the vocabulary");
                            return;
                        }
                        Err(e) => {
                            tracing::debug!("sonos favorites for the vocabulary: {e:#}");
                            tokio::time::sleep(Duration::from_secs(60)).await;
                        }
                    }
                }
            });
        }
        refresh(&sonos, &widgets).await;
        tick += 1;
        tokio::time::sleep(Duration::from_secs(cfg.poll_seconds.max(2))).await;
    }
}

/// One poll: find what to show and write the widget when it changes (or its TTL runs low).
async fn refresh(sonos: &Sonos, widgets: &Widgets) {
    let groups = sonos.groups();
    let mut playing: Vec<(Group, Track)> = Vec::new();
    for g in groups {
        if let Ok(Some(t)) = track(&g.ip).await {
            playing.push((g, t));
        }
    }
    let shown = sonos.state.lock().unwrap().shown.clone();
    let pick = choose(&playing, shown.as_ref().map(|(n, _)| n.as_str()), &sonos.room);
    let now = crate::clock::now_ms();
    let others: Vec<&(Group, Track)> = playing.iter().filter(|p| pick.is_none_or(|k| k.0.name != p.0.name)).collect();
    others_cards(sonos, widgets, &others, now);
    let mut state = sonos.state.lock().unwrap();
    match pick {
        None if state.shown.is_some() => {
            state.shown = None;
            drop(state);
            widgets.delete(SOURCE, ID);
        }
        None => {}
        Some((g, t)) => {
            let changed = state.shown.as_ref() != Some(&(g.name.clone(), t.clone()));
            if changed || now.saturating_sub(state.written_ms) > TTL * 1000 / 2 {
                state.shown = Some((g.name.clone(), t.clone()));
                state.written_ms = now;
                drop(state);
                // the page gets glassd's copy of the cover; the query changes with the cover
                let art = t.art.as_ref().map(|a| format!("{ART_PATH}?v={:x}", hash(a)));
                let incoming = json!({"kind": "now_playing", "title": t.title, "artist": t.artist, "art": art,
                    // it's happening now: ahead of the resting readouts, beside (not over) the forecast
                    "label": rooms_label(&g.rooms), "ttl": TTL, "size": "medium", "tier": "activity",
                    "icon": "music-note-beamed"});
                if let Err(e) =
                    serde_json::from_value(incoming).map_err(|e| e.to_string()).and_then(|n| widgets.put(SOURCE, ID, n))
                {
                    tracing::warn!("sonos widget: {e}");
                }
            }
        }
    }
}

/// A small card for each other group playing, written
/// when it changes or its TTL runs low, and dropped when that group stops.
fn others_cards(sonos: &Sonos, widgets: &Widgets, others: &[&(Group, Track)], now: u64) {
    let wanted: Vec<(String, String, &Track)> =
        others.iter().map(|(g, t)| (other_id(&g.name), rooms_label(&g.rooms), t)).collect();
    let (write, gone) = {
        let mut st = sonos.state.lock().unwrap();
        let gone: Vec<String> =
            st.others.keys().filter(|id| !wanted.iter().any(|(w, _, _)| w == *id)).cloned().collect();
        for id in &gone {
            st.others.remove(id);
        }
        let mut write = Vec::new();
        for (id, label, t) in &wanted {
            let fresh = st
                .others
                .get(id)
                .is_some_and(|(l, old, at)| l == label && old == *t && now.saturating_sub(*at) < TTL * 1000 / 2);
            if !fresh {
                st.others.insert(id.clone(), (label.clone(), (*t).clone(), now));
                write.push((id.clone(), label.clone(), (*t).clone()));
            }
        }
        (write, gone)
    };
    for id in gone {
        widgets.delete(SOURCE, &id);
    }
    for (id, label, t) in write {
        let art = t.art.as_ref().map(|a| format!("{ART_PATH}?card={id}&v={:x}", hash(a)));
        let incoming = json!({"kind": "now_playing", "title": t.title, "artist": t.artist, "art": art, "label": label, "ttl": TTL,
            "size": "small", "tier": "ambient", "icon": "music-note-beamed"});
        if let Err(e) =
            serde_json::from_value(incoming).map_err(|e| e.to_string()).and_then(|n| widgets.put(SOURCE, &id, n))
        {
            tracing::warn!("sonos widget {id}: {e}");
        }
    }
}

/// A group's rooms as a card label fits them: "Kitchen", "Kitchen + Office", "Kitchen + 3 rooms".
fn rooms_label(rooms: &[String]) -> String {
    match rooms {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] if a.len() + b.len() <= 20 => format!("{a} + {b}"),
        [first, rest @ ..] => format!("{first} + {} room{}", rest.len(), if rest.len() == 1 { "" } else { "s" }),
    }
}

/// The card id for another room's group: "room-living-room".
fn other_id(name: &str) -> String {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    format!("room-{}", &slug[..slug.len().min(30)])
}

/// Where the page loads the cover from.
pub const ART_PATH: &str = "/sonos/art";

fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// The group to show: the mirror's room first, then the one already shown, then the first.
fn choose<'a>(playing: &'a [(Group, Track)], shown: Option<&str>, room: &str) -> Option<&'a (Group, Track)> {
    let has = |g: &Group, name: &str| g.rooms.iter().any(|r| r.eq_ignore_ascii_case(name));
    playing
        .iter()
        .find(|(g, _)| !room.is_empty() && has(g, room))
        .or_else(|| shown.and_then(|s| playing.iter().find(|(g, _)| g.name == s)))
        .or_else(|| playing.first())
}

/// Speakers answering an SSDP search, by address.
async fn discover() -> anyhow::Result<Vec<String>> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\n\
        ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
    socket.send_to(search.as_bytes(), "239.255.255.250:1900").await?;
    let mut found = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while let Ok(Ok((n, from))) = tokio::time::timeout_at(deadline, socket.recv_from(&mut buf)).await {
        let ip = from.ip().to_string();
        if String::from_utf8_lossy(&buf[..n]).contains("Sonos") && !found.contains(&ip) {
            found.push(ip);
        }
    }
    found.sort();
    Ok(found)
}

/// The groups, from the first speaker that answers (every speaker knows the whole system).
async fn topology(speakers: &[String]) -> anyhow::Result<Vec<Group>> {
    let mut last = anyhow::anyhow!("no speakers found (set [sonos] speakers if discovery is blocked)");
    for ip in speakers {
        match soap(ip, "/ZoneGroupTopology/Control", "ZoneGroupTopology", "GetZoneGroupState", "").await {
            Ok(r) => return Ok(parse_groups(&unescape(&r))),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn parse_groups(state: &str) -> Vec<Group> {
    let mut groups = Vec::new();
    for zg in state.split("<ZoneGroup ").skip(1) {
        let Some(coordinator) = attr(zg, "Coordinator") else { continue };
        // members, without the satellites (subs, surrounds) nested inside them
        let mut members: Vec<(String, String, String)> = Vec::new();
        for m in zg.split("<ZoneGroupMember ").skip(1) {
            let head = m.split('>').next().unwrap_or_default();
            if attr(head, "Invisible") == Some("1") {
                continue;
            }
            let (Some(uuid), Some(name), Some(location)) =
                (attr(head, "UUID"), attr(head, "ZoneName"), attr(head, "Location"))
            else {
                continue;
            };
            let Some(ip) = location.strip_prefix("http://").and_then(|l| l.split(':').next()) else { continue };
            members.push((uuid.into(), name.into(), ip.into()));
        }
        let Some(pos) = members.iter().position(|(u, ..)| u == coordinator) else { continue };
        let lead = members.remove(pos);
        let mut rooms = vec![lead.1.clone()];
        rooms.extend(members.into_iter().map(|(_, n, _)| n).filter(|n| *n != lead.1));
        groups.push(Group { name: lead.1, rooms, ip: lead.2 });
    }
    groups.sort_by(|a, b| a.name.cmp(&b.name));
    groups
}

/// What a coordinator is playing, or None when it's stopped, paused, or carried by the TV's
/// audio (issue #34: the glass never shows the TV as a Sonos source).
async fn track(ip: &str) -> anyhow::Result<Option<Track>> {
    let t = av(ip, "GetTransportInfo", "").await?;
    if !matches!(between(&t, "<CurrentTransportState>", "<"), Some("PLAYING" | "TRANSITIONING")) {
        return Ok(None);
    }
    let info = av(ip, "GetPositionInfo", "").await?;
    let uri = between(&info, "<TrackURI>", "<").map(unescape).unwrap_or_default();
    // gate before the fallback below, which could name TV audio after a station
    if is_tv_input(&uri) {
        return Ok(None);
    }
    let meta = unescape(between(&info, "<TrackMetaData>", "</TrackMetaData>").unwrap_or_default());
    let mut parsed = parse_track(&uri, &meta);
    // radio: the station's name (and logo) are on the media, not the track
    if parsed.as_ref().is_none_or(|t| t.art.is_none()) {
        let media = av(ip, "GetMediaInfo", "").await.unwrap_or_default();
        let station = unescape(between(&media, "<CurrentURIMetaData>", "</CurrentURIMetaData>").unwrap_or_default());
        match &mut parsed {
            Some(t) => t.art = tag(&station, "upnp:albumArtURI").filter(|a| !a.is_empty()),
            None => {
                parsed = tag(&station, "dc:title").map(|title| Track {
                    title,
                    artist: None,
                    art: tag(&station, "upnp:albumArtURI"),
                })
            }
        }
    }
    let mut track = parsed.unwrap_or(Track { title: "Music".into(), artist: None, art: None });
    track.art = track
        .art
        .filter(|a| !a.is_empty())
        .map(|a| if a.starts_with('/') { format!("http://{ip}:1400{a}") } else { a });
    Ok(Some(track))
}

fn parse_track(uri: &str, meta: &str) -> Option<Track> {
    // the TV's spdif audio is never a source (issue #34); `track` also gates the URI before
    // the media-info fallback, so it can neither parse to a card nor rename itself
    if is_tv_input(uri) {
        return None;
    }
    if uri.starts_with("x-rincon-stream:") {
        return Some(Track { title: "Line-in".into(), artist: None, art: None });
    }
    // a station's "Artist - Title", when it sends one
    let art = tag(meta, "upnp:albumArtURI").filter(|a| !a.is_empty());
    if let Some(s) = tag(meta, "r:streamContent").filter(|s| !s.is_empty() && !s.starts_with("ZPSTR_")) {
        return Some(match s.split_once(" - ") {
            Some((artist, title)) => Track { title: title.trim().into(), artist: Some(artist.trim().into()), art },
            None => Track { title: s, artist: None, art },
        });
    }
    let title =
        tag(meta, "dc:title").filter(|t| !t.is_empty() && !t.starts_with("x-sonosapi") && !t.contains("://"))?;
    let artist = tag(meta, "dc:creator").or_else(|| tag(meta, "r:albumArtist")).filter(|a| !a.is_empty());
    Some(Track { title, artist, art })
}

const GROUP_VOLUME: &str = "/MediaRenderer/GroupRenderingControl/Control";

async fn av(ip: &str, action: &str, extra: &str) -> anyhow::Result<String> {
    soap(ip, "/MediaRenderer/AVTransport/Control", "AVTransport", action, &format!("<InstanceID>0</InstanceID>{extra}"))
        .await
}

async fn soap(ip: &str, path: &str, service: &str, action: &str, body: &str) -> anyhow::Result<String> {
    let envelope = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"urn:schemas-upnp-org:service:{service}:1\">{body}</u:{action}></s:Body></s:Envelope>"
    );
    let response = client()
        .post(format!("http://{ip}:1400{path}"))
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", format!("\"urn:schemas-upnp-org:service:{service}:1#{action}\""))
        .body(envelope)
        .send()
        .await
        .with_context(|| format!("reaching {ip}"))?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        let code = between(&text, "<errorCode>", "<").unwrap_or("?");
        anyhow::bail!("{action} failed ({status}, UPnP error {code})");
    }
    Ok(text)
}

fn client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(3)).build().expect("an http client"))
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = s.find(start)? + start.len();
    Some(&s[from..from + s[from..].find(end)?])
}

fn attr<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    between(s, &format!(" {name}=\""), "\"")
        .or_else(|| s.strip_prefix(&format!("{name}=\"")).and_then(|r| r.split('"').next()))
}

/// An element's text, with its own escaping undone.
fn tag(s: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let start = s.find(&open)?;
    let after = &s[start + open.len()..];
    let body = &after[after.find('>')? + 1..];
    Some(unescape(&body[..body.find(&format!("</{name}>"))?]).trim().to_string())
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let c = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = r#"<ZoneGroupState><ZoneGroups>
        <ZoneGroup Coordinator="RINCON_A" ID="RINCON_A:1"><ZoneGroupMember UUID="RINCON_A" Location="http://10.0.0.5:1400/xml/device_description.xml" ZoneName="Living Room"/></ZoneGroup>
        <ZoneGroup Coordinator="RINCON_T" ID="RINCON_T:2"><ZoneGroupMember UUID="RINCON_T" Location="http://10.0.0.6:1400/xml/device_description.xml" ZoneName="Theatre"><Satellite UUID="RINCON_S" Location="http://10.0.0.7:1400/x.xml" ZoneName="Sub" Invisible="1"/></ZoneGroupMember></ZoneGroup>
        <ZoneGroup Coordinator="RINCON_K" ID="RINCON_K:3"><ZoneGroupMember UUID="RINCON_D" Location="http://10.0.0.8:1400/x.xml" ZoneName="Dining Room"/><ZoneGroupMember UUID="RINCON_K" Location="http://10.0.0.9:1400/x.xml" ZoneName="Kitchen"/></ZoneGroup>
        <ZoneGroup Coordinator="RINCON_B" ID="RINCON_B:4"><ZoneGroupMember UUID="RINCON_B" Location="http://10.0.0.10:1400/x.xml" ZoneName="Boost" Invisible="1"/></ZoneGroup>
        </ZoneGroups></ZoneGroupState>"#;

    #[test]
    fn groups_lead_with_the_coordinator_and_skip_satellites() {
        let groups = parse_groups(STATE);
        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups[0],
            Group {
                name: "Kitchen".into(),
                rooms: vec!["Kitchen".into(), "Dining Room".into()],
                ip: "10.0.0.9".into()
            }
        );
        assert_eq!(groups[2].rooms, ["Theatre"]);
    }

    #[test]
    fn tracks_from_streams_radio_and_inputs() {
        let song = r#"<DIDL-Lite><item><dc:title>Hey Ya!</dc:title><dc:creator>OutKast</dc:creator><upnp:albumArtURI>/getaa?s=1&amp;u=x</upnp:albumArtURI></item></DIDL-Lite>"#;
        assert_eq!(
            parse_track("x-sonos-spotify:abc", song),
            Some(Track { title: "Hey Ya!".into(), artist: Some("OutKast".into()), art: Some("/getaa?s=1&u=x".into()) })
        );
        let radio = r#"<item><dc:title>x-sonosapi-stream:s123</dc:title><r:streamContent>Talking Heads - Once in a Lifetime</r:streamContent></item>"#;
        assert_eq!(
            parse_track("x-sonosapi-stream:s123", radio),
            Some(Track { title: "Once in a Lifetime".into(), artist: Some("Talking Heads".into()), art: None })
        );
        assert_eq!(
            parse_track(
                "x-sonosapi-stream:s123",
                "<item><dc:title>x-sonosapi-stream:s123</dc:title><r:streamContent></r:streamContent></item>"
            ),
            None
        );
        assert_eq!(parse_track("x-sonos-htastream:RINCON_T:spdif", ""), None); // the TV is never a source (#34)
        assert!(is_tv_input("x-sonos-htastream:RINCON_T:spdif") && !is_tv_input("x-rincon-stream:RINCON_L"));
        assert_eq!(unescape("Simon &amp; Garfunkel &#39;68 &lt;b&gt; &x"), "Simon & Garfunkel '68 <b> &x");
    }

    #[test]
    fn other_rooms_get_tidy_ids() {
        assert_eq!(super::other_id("Living Room"), "room-living-room");
        assert_eq!(super::other_id("Kid's  Room!"), "room-kid-s-room");
        let r = |v: &[&str]| super::rooms_label(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(r(&["Kitchen"]), "Kitchen");
        assert_eq!(r(&["Kitchen", "Office"]), "Kitchen + Office");
        assert_eq!(r(&["Kitchen", "Bedroom", "Dining Room", "Library"]), "Kitchen + 3 rooms");
    }

    #[test]
    fn the_mirrors_room_wins_then_the_one_already_shown() {
        let g = |name: &str| Group { name: name.into(), rooms: vec![name.into()], ip: String::new() };
        let t = Track { title: "x".into(), artist: None, art: None };
        let playing = vec![(g("Bedroom"), t.clone()), (g("Kitchen"), t.clone()), (g("Office"), t)];
        assert_eq!(choose(&playing, Some("Office"), "Kitchen").unwrap().0.name, "Kitchen");
        assert_eq!(choose(&playing, Some("Office"), "Garage").unwrap().0.name, "Office");
        assert_eq!(choose(&playing, None, "").unwrap().0.name, "Bedroom");
        assert!(choose(&[], None, "Kitchen").is_none());
    }

    fn fav(id: &str, name: &str, service: &str, kind: &str) -> Favorite {
        Favorite { id: id.into(), name: name.into(), service: service.into(), kind: kind.into() }
    }

    #[test]
    fn a_start_reads_the_name_then_the_default_then_the_first_playlist() {
        use super::{pick_favorite, pick_group};
        let favs = vec![
            fav("3", "Fear Inoculum", "Plex", "ALBUM"),
            fav("8", "Chill Mix", "Spotify", "PLAYLIST"),
            fav("10", "mint", "Spotify", "PLAYLIST"),
        ];
        // named: exact, case-blind, and a reading of it
        assert_eq!(pick_favorite(&favs, Some("mint"), ""), Ok(Some(&favs[2])));
        assert_eq!(pick_favorite(&favs, Some("MINT"), ""), Ok(Some(&favs[2])));
        assert_eq!(pick_favorite(&favs, Some("the chill mix"), ""), Ok(Some(&favs[1])));
        assert_eq!(pick_favorite(&favs, Some("chill"), ""), Ok(Some(&favs[1])));
        // bare: the house's default by name, else the first playlist (not the first favorite)
        assert_eq!(pick_favorite(&favs, None, "Fear Inoculum"), Ok(Some(&favs[0])));
        assert_eq!(pick_favorite(&favs, None, "no such thing"), Ok(Some(&favs[1])));
        assert_eq!(pick_favorite(&favs, None, ""), Ok(Some(&favs[1])));
        // an unknown name is nothing to start, so the ask can name what exists
        assert!(pick_favorite(&favs, Some("jazz"), "").unwrap_err().contains("no favorite called jazz"));
        // an exact favorite wins over one whose name merely contains it: "Chill" resolves even
        // beside "Chill Mix", by name and as the household's default
        let nested = vec![fav("6", "Chill", "Spotify", "PLAYLIST"), fav("8", "Chill Mix", "Spotify", "PLAYLIST")];
        assert_eq!(pick_favorite(&nested, Some("chill"), ""), Ok(Some(&nested[0])));
        assert_eq!(pick_favorite(&nested, Some("chill mix"), ""), Ok(Some(&nested[1])));
        assert_eq!(pick_favorite(&nested, None, "Chill"), Ok(Some(&nested[0])));
        // words are the boundary: no substring theft, and ambiguity is read back, not guessed
        let tricky = vec![
            fav("1", "Music", "Spotify", "PLAYLIST"),
            fav("2", "Trap Hits", "Spotify", "PLAYLIST"),
            fav("4", "Chill Mix", "Spotify", "PLAYLIST"),
            fav("5", "Deep Chill", "Spotify", "PLAYLIST"),
        ];
        assert!(pick_favorite(&tricky, Some("christmas music"), "").unwrap_err().contains("no favorite"));
        assert!(pick_favorite(&tricky, Some("rap"), "").unwrap_err().contains("no favorite"));
        let err = pick_favorite(&tricky, Some("chill"), "").unwrap_err();
        assert!(err.contains("Chill Mix") && err.contains("Deep Chill"), "{err}");
        // a house with no playlists still starts its first favorite
        let albums = vec![fav("1", "Doolittle", "Plex", "ALBUM")];
        assert_eq!(pick_favorite(&albums, None, ""), Ok(Some(&albums[0])));
        // the Control API names a group after its coordinator, "+ N" for the rest
        let groups = serde_json::json!({"groups": [
            {"id": "RINCON_A:1", "name": "Dining Room + 2"},
            {"id": "RINCON_B:2", "name": "Bedroom"},
        ]});
        assert_eq!(pick_group(&groups, "Dining Room").as_deref(), Some("RINCON_A:1"));
        assert_eq!(pick_group(&groups, "Bedroom").as_deref(), Some("RINCON_B:2"));
        assert_eq!(pick_group(&groups, "Kitchen"), None);
    }

    #[test]
    fn a_bare_start_picks_the_mirrors_room_not_the_shown_one() {
        let sonos = Sonos { room: "Bedroom".into(), ..Default::default() };
        let track = Track { title: "x".into(), artist: None, art: None };
        {
            let mut st = sonos.state.lock().unwrap();
            st.groups = vec![
                Group { name: "Kitchen".into(), rooms: vec!["Kitchen".into()], ip: "10.0.0.9".into() },
                Group { name: "Bedroom".into(), rooms: vec!["Bedroom".into()], ip: "10.0.0.4".into() },
            ];
            st.shown = Some(("Kitchen".into(), track));
        }
        // the widget shows the Kitchen because it plays; a fresh start still belongs to the mirror
        assert_eq!(sonos.start_target().unwrap().name, "Bedroom");
        // no speaker in the mirror's room: the shown group answers, and a lone group is fine
        let quiet = Sonos { room: "Study".into(), ..Default::default() };
        quiet.state.lock().unwrap().groups =
            vec![Group { name: "Garage".into(), rooms: vec!["Garage".into()], ip: "10.0.0.8".into() }];
        assert_eq!(quiet.start_target().unwrap().name, "Garage");
    }

    #[test]
    fn covers_resolve_to_the_requested_card() {
        let sonos = Sonos::default();
        let track = |art: &str| Track { title: "Song".into(), artist: None, art: Some(art.into()) };
        {
            let mut state = sonos.state.lock().unwrap();
            state.shown = Some(("Kitchen".into(), track("kitchen-cover")));
            state.others.insert("room-theatre".into(), ("Theatre".into(), track("theatre-cover"), 0));
        }
        assert_eq!(sonos.art_url(None).as_deref(), Some("kitchen-cover"));
        assert_eq!(sonos.art_url(Some("room-theatre")).as_deref(), Some("theatre-cover"));
        assert_eq!(sonos.art_url(Some("missing")), None);
    }
}

#[cfg(test)]
mod live {
    #[tokio::test]
    #[ignore = "needs Sonos speakers on the network"]
    async fn discover_and_read() {
        let found = super::discover().await;
        println!("found {found:?}");
        let groups = super::topology(&found.unwrap()).await.unwrap();
        println!("{groups:?}");
    }
}
