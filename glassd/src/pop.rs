//! Status pops: a change shown on the glass for a moment (a volume level, the video muted, the
//! network back), so a chirp has something to look at. The page draws {"t":"pop", text, level?,
//! value?, kind?} as a pill under the hint line that leaves on its own; a new one replaces it.
//! Not sticky: a page that connects later has nothing to catch up on.

use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::hub::Hub;

static HUB: OnceLock<Hub> = OnceLock::new();

pub fn init(hub: Hub) {
    let _ = HUB.set(hub);
}

/// What the pill's dot says, if anything.
#[derive(Clone, Copy)]
pub enum Kind {
    Plain,
    Ok,
    Warn,
    Off,
}

fn send(msg: Value) {
    if let Some(hub) = HUB.get() {
        hub.send(msg);
    }
}

/// A level 0-100 with a bar: "Volume 84", "Video 40". 0 reads as muted.
pub fn level(label: &str, level: f64) {
    let level = level.clamp(0.0, 100.0).round();
    if level <= 0.0 {
        return note(&format!("{label} muted"), Kind::Off);
    }
    send(json!({"t": "pop", "text": label, "level": level / 100.0, "value": level as i64}));
}

/// Just words, with a dot for ok / warn / off.
pub fn note(text: &str, kind: Kind) {
    let kind = match kind {
        Kind::Plain => Value::Null,
        Kind::Ok => json!("ok"),
        Kind::Warn => json!("warn"),
        Kind::Off => json!("off"),
    };
    send(json!({"t": "pop", "text": text, "kind": kind}));
}
