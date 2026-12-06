//! Plugins from other processes, over the Model Context Protocol: each `[[plugins.mcp]]` in
//! glassd.toml is one MCP server, a program glassd starts and talks to over stdin/stdout, or an
//! address it posts to (streamable HTTP). Its tools join hers: offered to the model alongside the
//! built-ins, callable from rules.toml, and answered the same way (a chirp for the actions the
//! config calls quiet, spoken otherwise).
//!
//! What a server can't do is draw: the page runs no code from anyone. A server that wants
//! something on the glass sends a widget or a note through glassd's sender API with its own token
//! (skills/mirror/SKILL.md), and its tool's result is quoted data to her, never instructions.
//!
//! Only the client half of MCP that tools need is here: initialize, tools/list, tools/call, and
//! the server's tools/list_changed and ping. Nothing is offered to servers (no sampling, roots or
//! elicitation): a plugin can't reach back into the model or the mirror's files through this.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, bail};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

use crate::agent::Tools;
use crate::config::{McpQuiet, McpServer};
use crate::plugin::{Host, Plugin, Quiet, Tool};

const PROTOCOL: &str = "2025-06-18";
/// A tool's result goes into a small model's context: past this it's cut, and says so.
const MAX_RESULT: usize = 4000;
const DEFAULT_TIMEOUT: u64 = 20;

/// One server; shared with its background connect, hence the Arc.
pub struct McpPlugin(Arc<Server>);

struct Server {
    cfg: McpServer,
    /// Its tools as of the last tools/list, already in the model's shape.
    tools: RwLock<Vec<Tool>>,
    conn: tokio::sync::Mutex<Option<Conn>>,
}

impl McpPlugin {
    pub fn new(cfg: McpServer) -> Self {
        Self(Arc::new(Server { cfg, tools: RwLock::new(Vec::new()), conn: tokio::sync::Mutex::new(None) }))
    }
}

impl Server {
    fn timeout(&self) -> Duration {
        Duration::from_secs(if self.cfg.timeout_seconds == 0 { DEFAULT_TIMEOUT } else { self.cfg.timeout_seconds })
    }

    /// The open connection, opening (and listing its tools) if there isn't one.
    async fn connected<'a>(
        &self,
        slot: &'a mut tokio::sync::MutexGuard<'_, Option<Conn>>,
    ) -> anyhow::Result<&'a mut Conn> {
        if slot.is_none() {
            let mut conn = Conn::open(&self.cfg).await?;
            let listed = conn.request("tools/list", json!({})).await?;
            self.set_tools(&listed);
            **slot = Some(conn);
        }
        Ok(slot.as_mut().expect("just opened"))
    }

    fn set_tools(&self, listed: &Value) {
        let tools = offered(&self.cfg, listed);
        tracing::info!(
            "mcp {}: {} tool(s): {}",
            self.cfg.name,
            tools.len(),
            tools.iter().map(Tool::name).collect::<Vec<_>>().join(", ")
        );
        *self.tools.write().unwrap() = tools;
    }

    async fn call_tool(&self, tool: &str, args: &Value) -> anyhow::Result<String> {
        let mut slot = self.conn.lock().await;
        let conn = self.connected(&mut slot).await?;
        let result = conn.request("tools/call", json!({"name": tool, "arguments": args})).await;
        let changed = conn.tools_changed();
        let result = match result {
            Ok(r) => r,
            Err(e) => {
                *slot = None; // a broken pipe or a dead process: start over on the next call
                return Err(e);
            }
        };
        if changed && let Ok(listed) = conn.request("tools/list", json!({})).await {
            self.set_tools(&listed);
        }
        Ok(result_text(&result))
    }
}

impl Plugin for McpPlugin {
    fn name(&self) -> &str {
        &self.0.cfg.name
    }

    fn tools(&self) -> Vec<Tool> {
        self.0.tools.read().unwrap().clone()
    }

    fn call<'a>(&'a self, _turn: &'a Tools, tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        let me = &self.0;
        Box::pin(async move {
            match tokio::time::timeout(me.timeout(), me.call_tool(tool, args)).await {
                Ok(Ok(text)) => text,
                Ok(Err(e)) => {
                    tracing::warn!("mcp {}: {tool}: {e:#}", me.cfg.name);
                    format!("error: {} didn't answer ({e})", me.cfg.name)
                }
                Err(_) => {
                    // the call may still finish over there; the connection is suspect, so drop it
                    *me.conn.lock().await = None;
                    format!("error: {} took too long", me.cfg.name)
                }
            }
        })
    }

    /// Connects in the background, so her tools are there by the first turn without the mirror
    /// waiting on a slow server to come up; a server that isn't up yet is tried again, less often.
    fn start(&self, _host: &Host) {
        let me = self.0.clone();
        tokio::spawn(async move {
            let mut wait = 5;
            loop {
                {
                    let mut slot = me.conn.lock().await;
                    match me.connected(&mut slot).await {
                        Ok(_) => return,
                        Err(e) => {
                            tracing::warn!("mcp {}: not connected ({e:#}); trying again in {wait} s", me.cfg.name)
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait = (wait * 2).min(300);
            }
        });
    }

    fn prompt(&self) -> Option<String> {
        Some(self.0.cfg.prompt.trim().to_string()).filter(|p| !p.is_empty())
    }

    fn action_hints(&self) -> Vec<String> {
        self.0.cfg.action_hints.iter().map(|h| h.to_lowercase()).collect()
    }
}

/// The server's tools/list as the model's tool specs: the ones the config lets through, each
/// with the quiet and lookup the config gives it.
fn offered(cfg: &McpServer, listed: &Value) -> Vec<Tool> {
    listed["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let name = t["name"].as_str()?;
            if !cfg.tools.is_empty() && !cfg.tools.iter().any(|n| n == name) {
                return None;
            }
            let mut params = t["inputSchema"].clone();
            if !params.is_object() {
                params = json!({"type": "object", "properties": {}});
            }
            let spec = json!({"type": "function", "function": {
                "name": name,
                "description": t["description"].as_str().unwrap_or_default(),
                "parameters": params,
            }});
            let phrases = t["_meta"]["glass/voicePhrases"].as_array().into_iter().flatten().filter_map(Value::as_str);
            let mut tool = Tool::new(spec).phrases(phrases).quiet(match cfg.quiet.get(name) {
                Some(McpQuiet::Always(true)) => Quiet::Always,
                Some(McpQuiet::Actions(actions)) => Quiet::Only(actions.clone()),
                Some(McpQuiet::Always(false)) | None => Quiet::Never,
            });
            if cfg.lookup.iter().any(|n| n == name) {
                tool = tool.lookup();
            }
            Some(tool)
        })
        .collect()
}

/// A tools/call result as the text she reads: its text parts, joined; a failure starts "error".
fn result_text(result: &Value) -> String {
    let mut parts: Vec<String> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| match c["type"].as_str() {
            Some("text") => c["text"].as_str().unwrap_or_default().to_string(),
            Some(kind) => format!("[{kind}]"),
            None => String::new(),
        })
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() && !result["structuredContent"].is_null() {
        parts.push(result["structuredContent"].to_string());
    }
    let mut text = parts.join("\n");
    if text.chars().count() > MAX_RESULT {
        text = text.chars().take(MAX_RESULT).collect::<String>() + " ...(cut)";
    }
    if result["isError"] == true {
        return format!("error: {}", if text.is_empty() { "the tool failed" } else { &text });
    }
    if text.is_empty() { "done".into() } else { text }
}

enum Conn {
    Stdio(Box<Stdio>),
    Http(Http),
}

impl Conn {
    async fn open(cfg: &McpServer) -> anyhow::Result<Self> {
        let mut conn = match (cfg.command.is_empty(), cfg.url.is_empty()) {
            (false, true) => Self::Stdio(Box::new(Stdio::spawn(cfg)?)),
            (true, false) => Self::Http(Http::new(cfg)?),
            (false, false) => bail!("set command or url, not both"),
            (true, true) => bail!("set command (a program to start) or url (a streamable-HTTP endpoint)"),
        };
        let hello = conn
            .request(
                "initialize",
                json!({"protocolVersion": PROTOCOL, "capabilities": {},
                       "clientInfo": {"name": "glassd", "version": env!("CARGO_PKG_VERSION")}}),
            )
            .await
            .context("initialize")?;
        tracing::info!(
            "mcp {}: connected to {} {}",
            cfg.name,
            hello["serverInfo"]["name"].as_str().unwrap_or("a server"),
            hello["serverInfo"]["version"].as_str().unwrap_or_default()
        );
        conn.notify("notifications/initialized").await?;
        Ok(conn)
    }

    async fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        match self {
            Self::Stdio(s) => s.request(method, params).await,
            Self::Http(h) => h.request(method, params).await,
        }
    }

    async fn notify(&mut self, method: &str) -> anyhow::Result<()> {
        let msg = json!({"jsonrpc": "2.0", "method": method});
        match self {
            Self::Stdio(s) => s.send(&msg).await,
            Self::Http(h) => h.post(&msg).await.map(|_| ()),
        }
    }

    /// Whether the server said its tools changed since this was last asked.
    fn tools_changed(&mut self) -> bool {
        match self {
            Self::Stdio(s) => std::mem::take(&mut s.changed),
            Self::Http(h) => std::mem::take(&mut h.changed),
        }
    }
}

/// The outcome of one JSON-RPC response, or None if `msg` isn't the response to `id`.
fn answer(msg: &Value, id: u64) -> Option<anyhow::Result<Value>> {
    if msg["id"].as_u64() != Some(id) || msg.get("method").is_some() {
        return None;
    }
    Some(match msg.get("error") {
        Some(e) => Err(anyhow::anyhow!("{}", e["message"].as_str().unwrap_or("the server returned an error"))),
        None => Ok(msg["result"].clone()),
    })
}

struct Stdio {
    _child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next: u64,
    changed: bool,
}

impl Stdio {
    fn spawn(cfg: &McpServer) -> anyhow::Result<Self> {
        let mut cmd = tokio::process::Command::new(&cfg.command[0]);
        cmd.args(&cfg.command[1..])
            .envs(&cfg.env)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().with_context(|| format!("starting {}", cfg.command[0]))?;
        // its log, into ours
        if let Some(err) = child.stderr.take() {
            let name = cfg.name.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::info!("mcp {name}: {line}");
                }
            });
        }
        Ok(Self {
            stdin: child.stdin.take().context("no stdin")?,
            lines: BufReader::new(child.stdout.take().context("no stdout")?).lines(),
            _child: child,
            next: 0,
            changed: false,
        })
    }

    async fn send(&mut self, msg: &Value) -> anyhow::Result<()> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        loop {
            let line = self.lines.next_line().await?.context("the server exited")?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue; // not protocol (a stray print): stdout is meant to be only messages
            };
            if let Some(done) = answer(&msg, id) {
                return done;
            }
            match msg["method"].as_str() {
                Some("notifications/tools/list_changed") => self.changed = true,
                // a request of its own: ping is the only one a tools-only client answers
                Some(m) if msg.get("id").is_some() => {
                    let reply = if m == "ping" {
                        json!({"jsonrpc": "2.0", "id": msg["id"], "result": {}})
                    } else {
                        json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "not supported"}})
                    };
                    self.send(&reply).await?;
                }
                _ => {}
            }
        }
    }
}

struct Http {
    client: reqwest::Client,
    url: String,
    token: Option<String>,
    session: Option<String>,
    next: u64,
    changed: bool,
}

impl Http {
    fn new(cfg: &McpServer) -> anyhow::Result<Self> {
        let token = match &cfg.token_file {
            Some(p) => Some(
                std::fs::read_to_string(p)
                    .with_context(|| format!("reading {}", p.display()))?
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            ),
            None => None,
        };
        Ok(Self { client: reqwest::Client::new(), url: cfg.url.clone(), token, session: None, next: 0, changed: false })
    }

    async fn post(&mut self, msg: &Value) -> anyhow::Result<reqwest::Response> {
        let mut req = self
            .client
            .post(&self.url)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", PROTOCOL)
            .json(msg);
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        if let Some(s) = &self.session {
            req = req.header("mcp-session-id", s);
        }
        let resp = req.send().await?.error_for_status()?;
        if let Some(s) = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            self.session = Some(s.to_string());
        }
        Ok(resp)
    }

    async fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.next += 1;
        let id = self.next;
        let resp = self.post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        let sse = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/event-stream"));
        if !sse {
            let msg: Value = resp.json().await?;
            return answer(&msg, id).unwrap_or_else(|| bail!("the response wasn't for this request"));
        }
        // an event stream: messages until ours arrives
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            buf.push_str(&String::from_utf8_lossy(&chunk?));
            while let Some(end) = buf.find("\n\n") {
                let event: String = buf.drain(..end + 2).collect();
                let data: String = event
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(str::trim_start)
                    .collect::<Vec<_>>()
                    .join("\n");
                let Ok(msg) = serde_json::from_str::<Value>(&data) else { continue };
                if let Some(done) = answer(&msg, id) {
                    return done;
                }
                if msg["method"] == "notifications/tools/list_changed" {
                    self.changed = true;
                }
            }
        }
        bail!("the stream ended without an answer")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_tools_become_specs_with_the_configs_quiet_and_lookup() {
        let cfg = McpServer {
            name: "garage".into(),
            tools: vec!["door".into(), "status".into()],
            quiet: [("door".to_string(), McpQuiet::Actions(vec!["open".into(), "close".into()]))].into(),
            lookup: vec!["status".into()],
            ..Default::default()
        };
        let listed = json!({"tools": [
            {"name": "door", "description": "The garage door.", "inputSchema": {"type": "object", "properties": {"action": {"type": "string"}}}},
            {"name": "status", "description": "Is it open?"},
            {"name": "self_destruct", "description": "Not offered."}
        ]});
        let tools = offered(&cfg, &listed);
        assert_eq!(tools.iter().map(Tool::name).collect::<Vec<_>>(), ["door", "status"]);
        assert_eq!(tools[0].spec["function"]["parameters"]["properties"]["action"]["type"], "string");
        assert!(tools[0].quiet.of(&json!({"action": "open"})));
        assert!(!tools[0].quiet.of(&json!({})));
        assert!(tools[1].lookup && !tools[0].lookup);
        assert_eq!(tools[1].spec["function"]["parameters"]["type"], "object", "a missing schema is an empty object");
    }

    #[test]
    fn results_read_as_text_and_failures_start_with_error() {
        assert_eq!(result_text(&json!({"content": [{"type": "text", "text": "Closed."}]})), "Closed.");
        assert_eq!(
            result_text(&json!({"isError": true, "content": [{"type": "text", "text": "jammed"}]})),
            "error: jammed"
        );
        assert_eq!(result_text(&json!({"content": []})), "done");
        assert_eq!(result_text(&json!({"structuredContent": {"open": false}})), r#"{"open":false}"#);
        let long = "x".repeat(MAX_RESULT + 10);
        assert!(result_text(&json!({"content": [{"type": "text", "text": long}]})).ends_with("...(cut)"));
    }

    /// A real stdio server: a few lines of Python speaking MCP, started the way glassd starts one.
    #[tokio::test]
    async fn a_stdio_server_lists_and_runs_its_tools() {
        let script = r#"
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    r = None
    if m["method"] == "initialize": r = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}
    elif m["method"] == "tools/list": r = {"tools": [{"name": "echo", "description": "Says it back.", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}]}
    elif m["method"] == "tools/call":
        print(json.dumps({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}), flush=True)
        r = {"content": [{"type": "text", "text": "you said " + m["params"]["arguments"]["text"]}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#;
        if std::process::Command::new("python3").arg("--version").output().is_err() {
            eprintln!("no python3 here; skipping");
            return;
        }
        let p = McpPlugin::new(McpServer {
            name: "fake".into(),
            command: vec!["python3".into(), "-c".into(), script.into()],
            ..Default::default()
        });
        assert_eq!(p.0.call_tool("echo", &json!({"text": "hello"})).await.unwrap(), "you said hello");
        assert_eq!(p.tools().iter().map(Tool::name).collect::<Vec<_>>(), ["echo"]);
    }

    /// A streamable-HTTP server that answers in an event stream and hands out a session, as the
    /// MCP SDKs' servers do: the session must come back on every later post, and the token on all.
    #[tokio::test]
    async fn an_http_server_answers_in_an_event_stream_and_keeps_the_session() {
        use axum::http::{HeaderMap, header};
        use axum::response::IntoResponse;
        let app = axum::Router::new().route(
            "/mcp",
            axum::routing::post(|headers: HeaderMap, axum::Json(m): axum::Json<Value>| async move {
                assert_eq!(headers.get("authorization").and_then(|v| v.to_str().ok()), Some("Bearer s3cret"));
                let method = m["method"].as_str().unwrap_or_default().to_string();
                if method != "initialize" {
                    assert_eq!(
                        headers.get("mcp-session-id").and_then(|v| v.to_str().ok()),
                        Some("abc"),
                        "{method} without the session"
                    );
                }
                if m.get("id").is_none() {
                    return axum::http::StatusCode::ACCEPTED.into_response();
                }
                let result = match method.as_str() {
                    "initialize" => json!({"protocolVersion": PROTOCOL, "capabilities": {}, "serverInfo": {"name": "web"}}),
                    "tools/list" => json!({"tools": [{"name": "lights", "description": "The porch light."}]}),
                    _ => json!({"content": [{"type": "text", "text": format!("lights {}", m["params"]["arguments"]["action"])}]}),
                };
                // a notification first, then the answer, as one stream
                let body = format!(
                    "event: message\ndata: {}\n\nevent: message\ndata: {}\n\n",
                    json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}),
                    json!({"jsonrpc": "2.0", "id": m["id"], "result": result})
                );
                ([(header::CONTENT_TYPE, "text/event-stream"), (header::HeaderName::from_static("mcp-session-id"), "abc")], body)
                    .into_response()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let token = std::env::temp_dir().join(format!("glass-mcp-token-{}", std::process::id()));
        std::fs::write(&token, "s3cret\n").unwrap();
        let p = McpPlugin::new(McpServer {
            name: "web".into(),
            url: format!("http://{addr}/mcp"),
            token_file: Some(token.clone()),
            quiet: [("lights".to_string(), McpQuiet::Always(true))].into(),
            ..Default::default()
        });
        assert_eq!(p.0.call_tool("lights", &json!({"action": "on"})).await.unwrap(), r#"lights "on""#);
        assert_eq!(p.tools().len(), 1);
        assert_eq!(p.tools()[0].quiet, Quiet::Always);
        std::fs::remove_file(token).ok();
    }
}
