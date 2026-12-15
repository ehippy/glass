//! Who may use the API, and for what.
//!
//! Every caller has its own token in `tokens.toml`, with scopes that limit what it can do and a
//! name it acts as (a note's sender, a widget's source), so one agent can't pose as another and
//! one leaked token can be revoked alone. The owner token (`notify.token`) can do everything
//! and act as anyone. Requests from this machine itself are trusted as the owner when
//! `trust_localhost` is on: the kiosk browser, local scripts and hooks.
//!
//! The page itself needs no token: it only loads files and reads /ws.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Leave and clear notes (POST/DELETE /api/notify, MQTT axon/notify/<name>).
    Notify,
    /// Create, update and delete its own widgets.
    Widgets,
    /// Ask her something as if it were said aloud (/api/ask). Can message agents.
    Ask,
    /// Make her say text verbatim (/api/say).
    Say,
    /// Change her mode (/api/mode).
    Mode,
    /// Put scenes on the display and read what it shows (/api/display, /api/screen).
    Display,
    /// Upload its own pictures for its notes and widgets (/api/pictures).
    Pictures,
    /// See and stop what other devices are casting at the mirror (/api/cast).
    Cast,
}

pub const ALL: [Scope; 8] =
    [Scope::Notify, Scope::Widgets, Scope::Ask, Scope::Say, Scope::Mode, Scope::Display, Scope::Pictures, Scope::Cast];

#[derive(Debug, Clone, PartialEq)]
pub struct Caller {
    pub name: String,
    pub scopes: Vec<Scope>,
    /// The owner: every scope, and may act as any sender.
    pub owner: bool,
}

impl Caller {
    fn owner() -> Self {
        Self { name: "owner".into(), scopes: ALL.to_vec(), owner: true }
    }

    pub fn require(&self, scope: Scope) -> Result<(), Response> {
        if self.scopes.contains(&scope) {
            Ok(())
        } else {
            Err((StatusCode::FORBIDDEN, format!("token for {} lacks the {scope:?} scope", self.name).to_lowercase())
                .into_response())
        }
    }

    /// The sender name a request may use: the owner names anyone, others only themselves.
    pub fn acts_as<'a>(&'a self, asked: Option<&'a str>) -> Result<&'a str, Response> {
        match asked {
            Some(a) if self.owner => Ok(a),
            Some(a) if a.eq_ignore_ascii_case(&self.name) => Ok(&self.name),
            Some(a) => Err((StatusCode::FORBIDDEN, format!("{} can't act as {a}", self.name)).into_response()),
            None => Ok(&self.name),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    token: String,
    scopes: Vec<Scope>,
}

#[derive(Clone)]
pub struct Auth {
    owner_token: String,
    callers: std::sync::Arc<BTreeMap<String, Caller>>,
    trust_localhost: bool,
}

impl Auth {
    /// Loads the owner token (made on first run) and the callers in `tokens_file`.
    pub fn load(owner_file: &Path, tokens_file: &Path, trust_localhost: bool) -> Self {
        let owner_token = load_or_make_token(owner_file);
        let entries: BTreeMap<String, Entry> = match std::fs::read_to_string(tokens_file) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                tracing::error!("{}: {e}; no caller tokens loaded", tokens_file.display());
                BTreeMap::new()
            }),
            Err(_) => BTreeMap::new(),
        };
        let mut callers = BTreeMap::new();
        for (name, e) in entries {
            if e.token.len() < 16 {
                tracing::warn!("{}: {name}'s token is too short; ignored", tokens_file.display());
                continue;
            }
            callers.insert(e.token, Caller { name, scopes: e.scopes, owner: false });
        }
        tracing::info!(
            "api: owner token plus {} caller token(s); localhost {}trusted",
            callers.len(),
            if trust_localhost { "" } else { "not " }
        );
        Self { owner_token, callers: callers.into(), trust_localhost }
    }

    /// Who a token belongs to, if anyone.
    pub fn check(&self, token: Option<&str>) -> Option<Caller> {
        let token = token?.trim();
        if token.is_empty() {
            None
        } else if constant_eq(token, &self.owner_token) {
            Some(Caller::owner())
        } else {
            self.callers.iter().find(|(t, _)| constant_eq(token, t)).map(|(_, c)| c.clone())
        }
    }

    fn caller(&self, parts: &Parts) -> Option<Caller> {
        let token =
            parts.headers.get("authorization").and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer "));
        if let Some(c) = self.check(token) {
            return Some(c);
        }
        let local = parts.extensions.get::<ConnectInfo<SocketAddr>>().is_some_and(|ci| ci.0.ip().is_loopback());
        (self.trust_localhost && local).then(Caller::owner)
    }
}

/// Extracts the authenticated caller, or answers 401.
impl<S: Send + Sync> FromRequestParts<S> for Caller
where
    Auth: axum::extract::FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = <Auth as axum::extract::FromRef<S>>::from_ref(state);
        auth.caller(parts)
            .ok_or_else(|| (StatusCode::UNAUTHORIZED, "needs Authorization: Bearer <token>").into_response())
    }
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut bytes);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// The owner token: read from `path`, or made up and saved there the first time.
fn load_or_make_token(path: &Path) -> String {
    if let Some(t) = std::fs::read_to_string(path).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        return t;
    }
    let token = random_token();
    match write_private(path, &format!("{token}\n")) {
        Ok(()) => tracing::info!("made an owner token in {}", path.display()),
        Err(e) => tracing::warn!("couldn't save the owner token to {}: {e}", path.display()),
    }
    token
}

/// `glassd token add <name> <scope>...`: makes a caller token and prints it once.
/// `glassd token list` / `glassd token remove <name>`.
pub fn command(tokens_file: &PathBuf, args: &[String]) -> anyhow::Result<()> {
    let mut entries: BTreeMap<String, Entry> = match std::fs::read_to_string(tokens_file) {
        Ok(text) => toml::from_str(&text)?,
        Err(_) => BTreeMap::new(),
    };
    let save = |entries: &BTreeMap<String, Entry>| -> anyhow::Result<()> {
        let body = toml::to_string(entries)?;
        write_private(
            tokens_file,
            &format!("# glassd API callers: `glassd token add|remove|list`. Restart glassd after changes.\n\n{body}"),
        )?;
        Ok(())
    };
    match args.first().map(String::as_str) {
        Some("add") => {
            let name = args
                .get(1)
                .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "usage: glassd token add <name> <scope>... (scopes: notify widgets ask say mode display pictures cast)"
                    )
                })?;
            let scopes = args[2..]
                .iter()
                .map(|s| toml::Value::String(s.to_lowercase()).try_into::<Scope>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| anyhow::anyhow!("scopes are: notify widgets ask say mode display pictures cast"))?;
            if scopes.is_empty() {
                anyhow::bail!("give at least one scope: notify widgets ask say mode display pictures cast");
            }
            let token = random_token();
            entries.insert(name.to_lowercase(), Entry { token: token.clone(), scopes });
            save(&entries)?;
            println!("{token}");
            eprintln!("{name}'s token is saved in {}; restart glassd to use it.", tokens_file.display());
        }
        Some("remove") => {
            let name = args.get(1).ok_or_else(|| anyhow::anyhow!("usage: glassd token remove <name>"))?;
            if entries.remove(&name.to_lowercase()).is_none() {
                anyhow::bail!("no token named {name}");
            }
            save(&entries)?;
            eprintln!("removed {name}; restart glassd to revoke it.");
        }
        Some("list") | None => {
            for (name, e) in &entries {
                println!(
                    "{name}: {}",
                    e.scopes.iter().map(|s| format!("{s:?}").to_lowercase()).collect::<Vec<_>>().join(" ")
                );
            }
        }
        Some(other) => anyhow::bail!("unknown token command {other}; use add, remove or list"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth() -> Auth {
        let callers = BTreeMap::from([(
            "hermes-token-0123456789".to_string(),
            Caller { name: "hermes".into(), scopes: vec![Scope::Notify, Scope::Widgets], owner: false },
        )]);
        Auth { owner_token: "owner-token-0123456789".into(), callers: callers.into(), trust_localhost: true }
    }

    #[test]
    fn tokens_map_to_callers() {
        let a = auth();
        assert!(a.check(Some("owner-token-0123456789")).unwrap().owner);
        assert_eq!(a.check(Some("hermes-token-0123456789")).unwrap().name, "hermes");
        assert!(a.check(Some("nope")).is_none());
        assert!(a.check(Some("")).is_none());
        assert!(a.check(None).is_none());
    }

    #[test]
    fn scopes_and_identity_are_enforced() {
        let hermes = auth().check(Some("hermes-token-0123456789")).unwrap();
        assert!(hermes.require(Scope::Notify).is_ok());
        assert!(hermes.require(Scope::Ask).is_err());
        assert_eq!(hermes.acts_as(None).unwrap(), "hermes");
        assert_eq!(hermes.acts_as(Some("Hermes")).unwrap(), "hermes");
        assert!(hermes.acts_as(Some("claude")).is_err());
        let owner = Caller::owner();
        assert_eq!(owner.acts_as(Some("claude")).unwrap(), "claude");
    }

    #[test]
    fn localhost_is_the_owner_only_when_trusted() {
        let req = |ip: &str| {
            let (mut parts, _) = axum::http::Request::new(()).into_parts();
            parts.extensions.insert(ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 5000)));
            parts
        };
        let a = auth();
        assert!(a.caller(&req("127.0.0.1")).unwrap().owner);
        assert!(a.caller(&req("192.168.1.20")).is_none());
        let strict = Auth { trust_localhost: false, ..a };
        assert!(strict.caller(&req("127.0.0.1")).is_none());
    }
}
