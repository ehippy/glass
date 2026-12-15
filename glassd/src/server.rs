//! Serves the page from disk, the /ws feed it listens to, and a small
//! command API so an agent (Hermes, an HA automation, curl) can drive the mirror.
//!
//! The page and /ws are open: the display needs no token. Every /api route takes an
//! authenticated `Caller` and checks its scope (see auth.rs).

use std::path::PathBuf;

use std::net::SocketAddr;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::http::{HeaderMap, HeaderValue, Uri, header};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

use crate::auth::{Auth, Caller, Scope};
use crate::hub::{Frame, Hub};
use crate::notify::{Incoming, Notifier};
use crate::voice::{Control, Mode};

#[derive(Clone)]
struct AppState {
    hub: Hub,
    /// The native brain's control channel; None for gabbie / none.
    ctl: Option<mpsc::Sender<Control>>,
    notes: Notifier,
    widgets: crate::widgets::Widgets,
    auth: Auth,
    art: crate::art::Art,
}

impl FromRef<AppState> for Auth {
    fn from_ref(st: &AppState) -> Auth {
        st.auth.clone()
    }
}

// The router's whole world, handed over once at startup rather than reached for from a global.
#[allow(clippy::too_many_arguments)]
pub async fn serve(
    listen: &str,
    web_root: PathBuf,
    hub: Hub,
    ctl: Option<mpsc::Sender<Control>>,
    notes: Notifier,
    widgets: crate::widgets::Widgets,
    auth: Auth,
    art: crate::art::Art,
) -> anyhow::Result<()> {
    let state = AppState { hub, ctl, notes, widgets, auth, art };
    let app = routes(state, &web_root);
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!("serving {} on http://{listen}", web_root.display());
    // peer addresses let requests from this machine count as the owner
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}

fn routes(state: AppState, web_root: &std::path::Path) -> Router {
    let app = Router::new()
        .route("/", get(|| async { Redirect::temporary("/pixels.html") }))
        .route("/ws", get(ws))
        .route("/api/screen", get(screen_state))
        .route("/api/display", post(display))
        .route("/api/center", get(center_get).put(center_put))
        .route("/api/settings", get(settings_get))
        .route("/api/settings/quiet-hours", axum::routing::put(quiet_hours_put))
        .route("/api/settings/holiday", axum::routing::put(holiday_put))
        .route("/api/settings/widget", axum::routing::put(settings_widget_put))
        .route("/api/scenes", get(scenes_get))
        .route("/api/scenes/{name}", axum::routing::put(scene_put))
        .route("/api/scenes/{name}/run", post(scene_run))
        .route("/api/scenes/{name}/arm", post(scene_arm))
        .route("/api/say", post(say_text))
        .route("/api/mode", post(set_mode))
        .route("/api/presence", post(report_presence))
        .route("/api/gesture", post(report_gesture))
        .route("/api/video", post(video))
        .route("/api/cast", get(cast_get).post(cast_post))
        .route("/api/ask", post(ask))
        .route("/api/notify", post(notify).delete(dismiss))
        .route("/api/vocabulary/{source}", get(vocabulary_get).put(vocabulary_put))
        .route("/api/vocabulary/{source}/{id}/correction", axum::routing::put(vocabulary_correct))
        .route("/api/widgets/{source}", get(widget_list))
        .route("/api/widgets/{source}/{id}", get(widget_get).put(widget_put).delete(widget_delete))
        .route("/api/pictures/{source}", get(picture_list))
        .route(
            "/api/pictures/{source}/{name}",
            axum::routing::put(picture_put)
                .delete(picture_delete)
                .layer(axum::extract::DefaultBodyLimit::max(crate::uploads::MAX_BYTES + 64 * 1024)),
        )
        .route("/art/{file}", get(cached_art))
        .route("/uploads/{source}/{file}", get(uploaded_art))
        .route("/video/media", get(video_media))
        .route("/video/subs", get(video_subs))
        .route("/health", get(|| async { "ok" }))
        .with_state(state)
        // what the plugins serve the page (the Sonos cover)
        .merge(crate::plugin::registry().routes());

    // Only browser assets are public. The repo also holds the daemon's private runtime files.
    [
        ("/pixels.html", "pixels.html"),
        ("/settings.html", "settings.html"),
        ("/widget-system.js", "widget-system.js"),
        ("/display-stage.js", "display-stage.js"),
        ("/video-stage.js", "video-stage.js"),
        ("/vendor/bootstrap-icons/bootstrap-icons.svg", "vendor/bootstrap-icons/bootstrap-icons.svg"),
    ]
    .into_iter()
    .fold(app, |app, (path, file)| {
        app.route_service(
            path,
            SetResponseHeader::overriding(
                ServeFile::new(web_root.join(file)),
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            ),
        )
    })
    // the page's own scripts and stylesheet, which pixels.html loads in order; the folder holds
    // nothing else
    .nest_service(
        "/page",
        SetResponseHeader::overriding(
            ServeDir::new(web_root.join("page")),
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ),
    )
}

type Reply = axum::response::Response;

#[derive(Deserialize)]
struct MediaQuery {
    g: u64,
}

#[derive(Deserialize)]
struct SubsQuery {
    g: u64,
    s: usize,
}

/// The subtitles the page shows with its video, as WebVTT (video.rs).
async fn video_subs(Query(q): Query<SubsQuery>) -> Reply {
    match crate::video::subs(q.g, q.s) {
        Some(stream) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("text/vtt; charset=utf-8")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
            axum::body::Body::from_stream(stream),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The video the page is playing, repackaged by ffmpeg (video.rs). Like the page and /ws, no token:
/// it's only ever the stream glassd itself started, by number.
async fn video_media(Query(q): Query<MediaQuery>) -> Reply {
    match crate::video::media(q.g) {
        Some(stream) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("video/mp4")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
            axum::body::Body::from_stream(stream),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A picture glassd fetched and re-encoded itself (art.rs).
async fn cached_art(State(st): State<AppState>, Path(file): Path<String>) -> Reply {
    match st.art.get(&file) {
        Some(jpeg) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg")),
                (header::CACHE_CONTROL, HeaderValue::from_static("max-age=86400")),
            ],
            jpeg.to_vec(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn screen_state(caller: Caller, State(st): State<AppState>) -> Result<Json<Value>, Reply> {
    caller.require(Scope::Display)?;
    Ok(Json(st.hub.refresh_screen().await))
}

/// A note from another agent: `{"title", "body"?, "level"?: info|notice|urgent, "from"?, "key"?,
/// "ttl"? seconds, "critical"?}`. Returns the note's id. `from` defaults to the caller's name;
/// only the owner may use another.
async fn notify(caller: Caller, State(st): State<AppState>, Json(mut note): Json<Incoming>) -> Result<Reply, Reply> {
    caller.require(Scope::Notify)?;
    note.from = Some(caller.acts_as(note.from.as_deref())?.to_string());
    Ok(match st.notes.ingest(note, None) {
        Ok(id) => (StatusCode::ACCEPTED, Json(serde_json::json!({"id": id}))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    })
}

#[derive(Deserialize)]
struct Dismiss {
    #[serde(default)]
    which: String,
}

/// `DELETE /api/notify {"which": "all" | id | words}`: the sender clears its own note when it no
/// longer matters (the garage got closed). Callers only clear their own notes; the owner, anyone's.
async fn dismiss(caller: Caller, State(st): State<AppState>, Json(body): Json<Dismiss>) -> Result<Json<Value>, Reply> {
    caller.require(Scope::Notify)?;
    let from = (!caller.owner).then_some(caller.name.as_str());
    Ok(Json(serde_json::json!({"dismissed": st.notes.dismiss_from(from, &body.which)})))
}

#[derive(Deserialize, Default)]
struct Connection {
    #[serde(default)]
    startup: bool,
    kiosk: bool,
}

fn local_camera_kiosk(kiosk: bool, peer: SocketAddr, origin: Option<&HeaderValue>) -> bool {
    kiosk
        && peer.ip().is_loopback()
        && origin.and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<Uri>().ok()).is_some_and(|uri| {
            matches!(uri.scheme_str(), Some("http" | "https"))
                && uri.host().is_some_and(|host| {
                    host == "localhost"
                        || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
                })
        })
}

#[cfg(test)]
#[test]
fn camera_previews_require_a_loopback_kiosk_and_loopback_origin() {
    let local = "127.0.0.1:45678".parse().unwrap();
    let remote = "192.0.2.20:45678".parse().unwrap();
    let kiosk = HeaderValue::from_static("http://localhost:8000");
    let site = HeaderValue::from_static("https://example.com");
    assert!(local_camera_kiosk(true, local, Some(&kiosk)));
    assert!(!local_camera_kiosk(false, local, Some(&kiosk)));
    assert!(!local_camera_kiosk(true, remote, Some(&kiosk)));
    assert!(!local_camera_kiosk(true, local, Some(&site)));
    assert!(!local_camera_kiosk(true, local, None));
}

async fn ws(
    Query(connection): Query<Connection>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
    State(st): State<AppState>,
) -> impl IntoResponse {
    let camera = local_camera_kiosk(connection.kiosk, peer, headers.get(header::ORIGIN));
    upgrade.on_upgrade(move |socket| async move {
        if connection.startup
            && let Some(tx) = st.ctl
        {
            let _ = tx.try_send(Control::Greet(std::time::Instant::now()));
        }
        feed(socket, st.hub, camera).await
    })
}

async fn feed(socket: WebSocket, hub: Hub, camera: bool) {
    let id = hub.connect_display();
    feed_display(socket, hub.clone(), id, camera).await;
    hub.disconnect_display(id);
}
async fn feed_display(mut socket: WebSocket, hub: Hub, id: u64, camera: bool) {
    let mut rx = hub.subscribe();
    let mut camera_rx = camera.then(|| hub.subscribe_camera());
    for msg in hub.snapshot() {
        if socket.send(Message::Text(msg.as_ref().into())).await.is_err() {
            return;
        }
    }
    loop {
        tokio::select! {
            msg = rx.recv() => match msg {
                Ok(frame) => {
                    let msg = match frame {
                        Frame::Text(text) => Message::Text(text.as_ref().into()),
                        Frame::Binary(data) => Message::Binary(data),
                    };
                    if socket.send(msg).await.is_err() {
                        return;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue, // slow tab: drop old audio frames
                Err(broadcast::error::RecvError::Closed) => return,
            },
            preview = async {
                match &mut camera_rx {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                if let Ok(text) = preview
                    && socket.send(Message::Text(text.as_ref().into())).await.is_err() {
                        return;
                    }
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(Message::Text(text))) if text.len()<=32768 => {
                    if let Ok(message)=serde_json::from_str::<Value>(&text) {
                        if message["t"]=="screen_report" { hub.record_screen(id,message["report"].clone()); }
                        // only the mirror's own kiosk can say it lost the video (a reload): another
                        // browser opening the page mustn't restart the mirror's stream
                        if message["t"]=="video_state" && (message["empty"]!=true || camera_rx.is_some()) {
                            crate::video::page_report(&message);
                        }
                    }
                },
                _ => {}
            },
        }
    }
}

/// Passes any JSON straight to the page, e.g.
async fn center_get(caller: Caller, State(st): State<AppState>) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    Ok(Json(st.widgets.center.get()).into_response())
}
async fn center_put(
    caller: Caller,
    State(st): State<AppState>,
    Json(p): Json<crate::center::Preference>,
) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    Ok(match st.widgets.center.set(p) {
        Ok(p) => Json(p).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    })
}

fn settings_owner(caller: &Caller) -> Result<(), Reply> {
    if caller.owner { Ok(()) } else { Err(StatusCode::FORBIDDEN.into_response()) }
}

async fn settings_get(caller: Caller, State(st): State<AppState>) -> Result<Json<Value>, Reply> {
    settings_owner(&caller)?;
    Ok(Json(serde_json::json!({
        "quiet_hours":st.hub.quiet_hours.get(),"widgets":st.widgets.catalog(),"preferences":st.widgets.preferences(),
        "scenes":st.hub.scenes.list(),"scene_slots":crate::scenes::SLOTS,
        "holiday":crate::holiday::get().filter(|_| crate::plugin::registry().has("holiday")).map(|h| h.settings())
    })))
}

#[derive(Deserialize)]
struct HolidaySetting {
    mode: String,
}

async fn holiday_put(caller: Caller, Json(body): Json<HolidaySetting>) -> Result<Reply, Reply> {
    settings_owner(&caller)?;
    let Some(holiday) = crate::holiday::get() else { return Err(StatusCode::NOT_FOUND.into_response()) };
    Ok(match holiday.set(&body.mode) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

#[derive(Deserialize)]
struct QuietHoursSetting {
    window: String,
}

async fn quiet_hours_put(
    caller: Caller,
    State(st): State<AppState>,
    Json(body): Json<QuietHoursSetting>,
) -> Result<Reply, Reply> {
    settings_owner(&caller)?;
    Ok(match st.hub.quiet_hours.set(&body.window) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

#[derive(Deserialize)]
struct WidgetSetting {
    id: String,
    action: String,
    slot: Option<String>,
    size: Option<crate::widgets::Size>,
}

async fn settings_widget_put(
    caller: Caller,
    State(st): State<AppState>,
    Json(body): Json<WidgetSetting>,
) -> Result<Reply, Reply> {
    settings_owner(&caller)?;
    Ok(match st.widgets.configure(&body.id, &body.action, None, body.slot.as_deref(), body.size) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

async fn scenes_get(caller: Caller, State(st): State<AppState>) -> Result<Json<serde_json::Value>, Reply> {
    caller.require(Scope::Display)?;
    Ok(Json(serde_json::json!(st.hub.scenes.list())))
}

async fn scene_put(
    caller: Caller,
    State(st): State<AppState>,
    Path(name): Path<String>,
    Json(scene): Json<crate::scenes::Scene>,
) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    if !caller.owner {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok(match st.hub.scenes.save(&name, scene) {
        Ok(()) => {
            st.widgets.publish_catalog();
            // Issue #14: an edit to the scene the mirror is showing lands live here too.
            if crate::scenes::scene_key(&name).ok().as_deref() == st.hub.scenes.running().as_deref() {
                let _ = st.hub.scenes.run(&name, &st.hub);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

async fn scene_arm(caller: Caller, State(st): State<AppState>, Path(name): Path<String>) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    Ok(match st.hub.scenes.arm(&name, &st.hub) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

async fn scene_run(caller: Caller, State(st): State<AppState>, Path(name): Path<String>) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    Ok(match st.hub.scenes.run(&name, &st.hub) {
        Ok(_) => StatusCode::ACCEPTED.into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    })
}

/// `{"t":"show","scene":"clock"}` or `{"t":"state","state":"think"}`.
async fn display(caller: Caller, State(st): State<AppState>, Json(mut msg): Json<Value>) -> Result<Reply, Reply> {
    caller.require(Scope::Display)?;
    if !msg.is_object() {
        return Ok((StatusCode::BAD_REQUEST, "expected a JSON object").into_response());
    }
    if msg.get("t").is_none() {
        msg["t"] = "show".into();
    }
    if msg["t"] == "center" {
        let mut settings = msg.clone();
        settings.as_object_mut().unwrap().remove("t");
        if let Some(rotate) = settings.as_object_mut().unwrap().remove("rotate")
            && settings.get("mode").is_none()
        {
            settings["mode"] = if rotate == true { "rotation" } else { "pinned" }.into();
        }
        return Ok(match serde_json::from_value::<crate::center::Preference>(settings) {
            Ok(p) => match st.widgets.center.set(p) {
                Ok(p) => Json(p).into_response(),
                Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
            },
            Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        });
    }
    st.hub.send(msg);
    Ok((StatusCode::OK, "ok").into_response())
}

#[derive(Deserialize)]
struct Say {
    text: String,
}

async fn say_text(caller: Caller, State(st): State<AppState>, Json(body): Json<Say>) -> Result<Reply, Reply> {
    caller.require(Scope::Say)?;
    Ok(match st.ctl {
        Some(tx) => match tx.try_send(Control::Say(body.text)) {
            Ok(()) => (StatusCode::ACCEPTED, "queued"),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
        },
        None => (StatusCode::NOT_IMPLEMENTED, "the active brain can't speak on request"),
    }
    .into_response())
}

#[derive(Deserialize)]
struct SetMode {
    mode: Mode,
}

/// `{"action":"play","query":"cowboy bebop"|"source":"youtube",...}`: the same as the voice
/// tool (see video.rs); the reply is what she'd say.
async fn video(caller: Caller, Json(body): Json<Value>) -> Result<String, Reply> {
    caller.require(Scope::Display)?;
    Ok(crate::video::act(&body).await)
}

/// `{"action":"status"|"stop"|"pair"|"forget"}`: the same as the voice tool (see cast.rs); the
/// reply is what she'd say.
async fn cast_post(caller: Caller, Json(body): Json<Value>) -> Result<String, Reply> {
    caller.require(Scope::Cast)?;
    Ok(crate::cast::act(&body).await)
}

/// Who is casting, and the devices that may: what the glass knows, not what the page guesses.
async fn cast_get(caller: Caller) -> Result<Json<Value>, Reply> {
    caller.require(Scope::Cast)?;
    Ok(Json(crate::cast::status()))
}

#[derive(Deserialize)]
struct PresenceReport {
    status: crate::presence::Status,
}

async fn report_presence(
    caller: Caller,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<AppState>,
    Json(report): Json<PresenceReport>,
) -> Result<Reply, Reply> {
    caller.require(Scope::Mode)?;
    if !peer.ip().is_loopback() {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    st.hub.presence.record(report.status);
    let mode = if st.hub.gesture_enabled() { "gesture" } else { "ambient" };
    Ok((StatusCode::NO_CONTENT, [("X-Glass-Vision-Mode", mode)]).into_response())
}

#[derive(Deserialize)]
struct GestureReport {
    hand: Option<crate::vision::Hand>,
}

async fn report_gesture(
    caller: Caller,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<AppState>,
    Json(report): Json<GestureReport>,
) -> Result<StatusCode, Reply> {
    caller.require(Scope::Mode)?;
    if !peer.ip().is_loopback() {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if report.hand.as_ref().is_some_and(|hand| !hand.valid()) {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    st.hub.gesture_cursor(report.hand);
    Ok(StatusCode::NO_CONTENT)
}

/// `{"mode":"off"|"ambient"|"active"}`, e.g. screen off at bedtime from HA.
/// Without the native brain there's no conversation to manage, so it just sets the display.
async fn set_mode(caller: Caller, State(st): State<AppState>, Json(body): Json<SetMode>) -> Result<Reply, Reply> {
    caller.require(Scope::Mode)?;
    Ok(match st.ctl {
        Some(tx) => match tx.try_send(Control::Mode(body.mode)) {
            Ok(()) => (StatusCode::ACCEPTED, "ok"),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
        },
        None => {
            st.hub.state(match body.mode {
                Mode::Off => "off",
                Mode::Ambient => "ambient",
                Mode::Active => "listen",
            });
            (StatusCode::OK, "ok")
        }
    }
    .into_response())
}

/// `{"text":"..."}`: a typed request, handled exactly like a spoken one.
async fn ask(caller: Caller, State(st): State<AppState>, Json(body): Json<Say>) -> Result<Reply, Reply> {
    caller.require(Scope::Ask)?;
    Ok(match st.ctl {
        Some(tx) => match tx.try_send(Control::Ask(body.text)) {
            Ok(()) => (StatusCode::ACCEPTED, "queued"),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
        },
        None => (StatusCode::NOT_IMPLEMENTED, "the active brain can't take requests"),
    }
    .into_response())
}

/// Widgets belong to a source; callers manage only their own (the owner, anyone's).
fn widget_owner(caller: &Caller, source: &str) -> Result<(), Reply> {
    caller.require(Scope::Widgets)?;
    caller.acts_as(Some(source)).map(|_| ())
}

async fn vocabulary_get(caller: Caller, State(st): State<AppState>, Path(source): Path<String>) -> Result<Reply, Reply> {
    widget_owner(&caller, &source)?;
    let mut catalog = st.hub.vocabulary.catalog();
    if source == "gamer-backlog" {
        catalog.entry(source.clone()).or_insert_with(|| st.widgets.backlog_vocabulary());
    }
    Ok(Json(catalog.remove(&source).unwrap_or_default()).into_response())
}

async fn vocabulary_put(
    caller: Caller, State(st): State<AppState>, Path(source): Path<String>,
    Json(entries): Json<Vec<crate::vocabulary::Entry>>,
) -> Result<StatusCode, Reply> {
    widget_owner(&caller, &source)?;
    if crate::plugin::registry().has(&source) {
        return Err((StatusCode::FORBIDDEN, "source belongs to an installed plugin").into_response());
    }
    st.hub.vocabulary.publish(&source, entries)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn vocabulary_correct(
    caller: Caller, State(st): State<AppState>, Path((source, id)): Path<(String, String)>,
    Json(correction): Json<crate::vocabulary::Correction>,
) -> Result<StatusCode, Reply> {
    settings_owner(&caller)?;
    st.hub.vocabulary.correct(&source, &id, correction)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn widget_list(caller: Caller, State(st): State<AppState>, Path(source): Path<String>) -> Result<Reply, Reply> {
    widget_owner(&caller, &source)?;
    Ok(Json(st.widgets.list(&source)).into_response())
}
async fn widget_get(
    caller: Caller,
    State(st): State<AppState>,
    Path((source, id)): Path<(String, String)>,
) -> Result<Reply, Reply> {
    widget_owner(&caller, &source)?;
    Ok(match st.widgets.list(&source).into_iter().find(|w| w.id == id) {
        Some(w) => Json(w).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}
async fn widget_put(
    caller: Caller,
    State(st): State<AppState>,
    Path((source, id)): Path<(String, String)>,
    Json(n): Json<crate::widgets::Incoming>,
) -> Result<Reply, Reply> {
    widget_owner(&caller, &source)?;
    Ok(match st.widgets.put(&source, &id, n) {
        Ok(w) => Json(w).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    })
}
async fn widget_delete(
    caller: Caller,
    State(st): State<AppState>,
    Path((source, id)): Path<(String, String)>,
) -> Result<Reply, Reply> {
    widget_owner(&caller, &source)?;
    Ok(if st.widgets.delete(&source, &id) { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }.into_response())
}

/// Pictures belong to a source like widgets do, and uploading them is its own scope.
fn picture_owner(caller: &Caller, source: &str) -> Result<(), Reply> {
    caller.require(Scope::Pictures)?;
    caller.acts_as(Some(source)).map(|_| ())
}
#[derive(Deserialize)]
struct PictureTtl {
    ttl: Option<u64>,
}
/// `PUT /api/pictures/<source>/<name>?ttl=<seconds>` with the picture itself as the body (JPEG,
/// PNG or WebP). Answers with what to put in a note's or a widget's `art`: `"@<name>"`.
async fn picture_put(
    caller: Caller,
    State(st): State<AppState>,
    Path((source, name)): Path<(String, String)>,
    Query(q): Query<PictureTtl>,
    body: axum::body::Bytes,
) -> Result<Reply, Reply> {
    picture_owner(&caller, &source)?;
    Ok(match st.widgets.uploads().put(&source, &name, &body, q.ttl) {
        Ok(p) => Json(serde_json::json!({
            "art": format!("@{}", p.name), "path": p.path(), "aspect": p.aspect, "expires_ms": p.expires_ms,
        }))
        .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    })
}
async fn picture_list(caller: Caller, State(st): State<AppState>, Path(source): Path<String>) -> Result<Reply, Reply> {
    picture_owner(&caller, &source)?;
    Ok(Json(st.widgets.uploads().list(&source)).into_response())
}
async fn picture_delete(
    caller: Caller,
    State(st): State<AppState>,
    Path((source, name)): Path<(String, String)>,
) -> Result<Reply, Reply> {
    picture_owner(&caller, &source)?;
    Ok(if st.widgets.uploads().delete(&source, &name) { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }
        .into_response())
}
/// An uploaded picture, for the page (open, like /art: the page has no token).
async fn uploaded_art(State(st): State<AppState>, Path((source, file)): Path<(String, String)>) -> Reply {
    match st.widgets.uploads().read(&source, &file) {
        Some(jpeg) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg")),
                // the name carries the picture's hash: a replaced one is a new path
                (header::CACHE_CONTROL, HeaderValue::from_static("max-age=604800, immutable")),
            ],
            jpeg,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod settings_routes {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request};
    use tower::ServiceExt as _;

    #[tokio::test]
    async fn phone_settings_require_owner_and_only_browser_assets_are_public() {
        let root = std::env::temp_dir().join(format!("glass-settings-http-{}", std::process::id()));
        std::fs::create_dir_all(root.join("glassd")).unwrap();
        std::fs::write(root.join("settings.html"), "<h1>Settings</h1>").unwrap();
        std::fs::create_dir_all(root.join("page")).unwrap();
        std::fs::write(root.join("page/boot.js"), "'use strict';").unwrap();
        std::fs::write(root.join("glassd/owner.token"), "fixture-owner-token").unwrap();
        let mut hub = Hub::new();
        hub.quiet_hours = crate::settings::QuietHours::load(root.join("quiet-hours.txt"), "22:30-07:00".into());
        hub.scenes = crate::scenes::Scenes::load(root.join("saved-scenes.json"));
        let state = AppState {
            ctl: None,
            notes: Notifier::new(hub.clone(), None),
            widgets: crate::widgets::Widgets::new(hub.clone(), root.join("widgets.json")),
            auth: Auth::load(&root.join("glassd/owner.token"), &root.join("tokens.toml"), false),
            art: crate::art::Art::new(&crate::config::Config::default().art),
            hub,
        };
        let app = routes(state, &root);
        let call = |method: Method, path: &str, owner: bool, body: &'static str| {
            let mut request = Request::builder().method(method).uri(path).header("content-type", "application/json");
            if owner {
                request = request.header("authorization", "Bearer fixture-owner-token");
            }
            app.clone().oneshot(request.body(Body::from(body)).unwrap())
        };
        assert_eq!(call(Method::GET, "/settings.html", false, "").await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(Method::GET, "/glassd/owner.token", false, "").await.unwrap().status(), StatusCode::NOT_FOUND);
        assert_eq!(call(Method::GET, "/page/boot.js", false, "").await.unwrap().status(), StatusCode::OK);
        assert_ne!(call(Method::GET, "/page/../glassd/owner.token", false, "").await.unwrap().status(), StatusCode::OK);
        assert_ne!(
            call(Method::GET, "/page/%2e%2e/glassd/owner.token", false, "").await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(call(Method::GET, "/api/settings", false, "").await.unwrap().status(), StatusCode::UNAUTHORIZED);
        assert_eq!(call(Method::GET, "/api/settings", true, "").await.unwrap().status(), StatusCode::OK);
        assert_eq!(
            call(Method::PUT, "/api/settings/quiet-hours", true, r#"{"window":"23:00-06:30"}"#).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(std::fs::read_to_string(root.join("quiet-hours.txt")).unwrap(), "23:00-06:30");
        assert_eq!(
            call(
                Method::PUT,
                "/api/scenes/reading",
                true,
                r#"{"brightness":0.35,"seconds":90,"widgets":{"local/weather":"bottom-left"}}"#
            )
            .await
            .unwrap()
            .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(Method::POST, "/api/scenes/reading/run", true, "").await.unwrap().status(),
            StatusCode::ACCEPTED
        );
        assert_eq!(
            call(Method::PUT, "/api/vocabulary/gamer-backlog", false, "[]").await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(Method::PUT, "/api/vocabulary/gamer-backlog", true,
                r#"[{"id":"88","name":"Gufo II"}]"#).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(Method::PUT, "/api/vocabulary/gamer-backlog/88/correction", true,
                r#"{"aliases":["goo foe two"]}"#).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod picture_routes {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request};
    use tower::ServiceExt as _;

    #[tokio::test]
    async fn an_agent_uploads_a_screenshot_puts_it_on_a_note_and_the_page_loads_it() {
        let root = std::env::temp_dir().join(format!("glass-pictures-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("glassd")).unwrap();
        std::fs::write(root.join("glassd/owner.token"), "fixture-owner-token").unwrap();
        std::fs::write(
            root.join("tokens.toml"),
            "[claude]\ntoken = \"claude-token-0123456789\"\nscopes = [\"notify\", \"widgets\", \"pictures\"]\n\
             [plain]\ntoken = \"plain-token-0123456789\"\nscopes = [\"notify\", \"widgets\"]\n",
        )
        .unwrap();
        let hub = Hub::new();
        let widgets = crate::widgets::Widgets::new(hub.clone(), root.join("widgets.json"));
        let notes = Notifier::new(hub.clone(), None);
        notes.use_uploads(widgets.uploads().clone());
        let state = AppState {
            ctl: None,
            notes: notes.clone(),
            widgets,
            auth: Auth::load(&root.join("glassd/owner.token"), &root.join("tokens.toml"), false),
            art: crate::art::Art::new(&crate::config::Config::default().art),
            hub,
        };
        let app = routes(state, &root);
        let call = |method: Method, path: &str, token: &str, content: &str, body: Vec<u8>| {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", content)
                .header("authorization", format!("Bearer {token}"));
            app.clone().oneshot(request.body(Body::from(body)).unwrap())
        };
        let read = |r: axum::response::Response| async move {
            axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()
        };
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(1200, 800, image::Rgb([10, 10, 10]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();

        // without the pictures scope: refused
        let r = call(Method::PUT, "/api/pictures/plain/shot", "plain-token-0123456789", "image/png", png.clone())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        // not as someone else
        let r = call(Method::PUT, "/api/pictures/hermes/shot", "claude-token-0123456789", "image/png", png.clone())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        let r =
            call(Method::PUT, "/api/pictures/claude/shot", "claude-token-0123456789", "image/png", png).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let up: Value = serde_json::from_slice(&read(r).await).unwrap();
        assert_eq!(up["art"], "@shot");
        let path = up["path"].as_str().unwrap().to_string();

        let note = br#"{"title":"Settings page is live","art":"@shot"}"#.to_vec();
        let r = call(Method::POST, "/api/notify", "claude-token-0123456789", "application/json", note).await.unwrap();
        assert_eq!(r.status(), StatusCode::ACCEPTED);
        assert_eq!(notes.active()[0].art.as_deref(), Some(path.as_str()));
        // a picture that isn't one of its own uploads is refused, not dropped quietly
        let bad = br#"{"title":"x","art":"https://tracker.example/p.png"}"#.to_vec();
        let r = call(Method::POST, "/api/notify", "claude-token-0123456789", "application/json", bad).await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);

        let gallery = br#"{"kind":"gallery","label":"Photos","pictures":[{"art":"@shot","caption":"Lake"}]}"#.to_vec();
        let r = call(Method::PUT, "/api/widgets/claude/photos", "claude-token-0123456789", "application/json", gallery)
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let w: Value = serde_json::from_slice(&read(r).await).unwrap();
        assert_eq!(w["pictures"][0]["art"], path.as_str());

        let r = app
            .clone()
            .oneshot(Request::get(path.split('?').next().unwrap()).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(&read(r).await[..2], &[0xFF, 0xD8]);
        let r = app
            .clone()
            .oneshot(Request::get("/uploads/claude/..%2Findex.json").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(root);
    }
}
