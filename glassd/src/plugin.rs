//! Plugins: what the mirror can do beyond her core. The core is the voice, the screen, widgets,
//! timers, the weather, notes, memory and help; everything else (the household's to-dos, its
//! speakers, its meal planner, a homelab's dashboards, tools from another
//! process over MCP) comes in through this one trait, so a mirror that doesn't want a thing
//! simply doesn't have it: not in her tool offer, not in her prompt, absent from display hints,
//! not in the fast-path rules.
//!
//! A plugin may offer tools (with the same JSON schema the model sees), start background work
//! (pollers that keep a widget fresh), add a sentence to her tool rules, serve a route, and
//! answer a few hooks the core asks every plugin (the morning brief's to-dos, the mirror going
//! to sleep, a message going to the page). Built-in plugins live in `src/plugins/`; the
//! household ones are cargo features (see Cargo.toml), and any can be turned off at runtime with
//! `[plugins] disabled`. Out-of-process plugins are MCP servers (`[[plugins.mcp]]`, mcp.rs).

use std::sync::{Arc, OnceLock};

use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::agent::Tools;
use crate::config::Config;

/// Whether a call of a tool is a plain action, answered with a chirp instead of words ("louder",
/// "pause"), rather than a question or something that needs explaining. Decided on the call's
/// `action` argument, which defaults to "now" (a question) when it's left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Quiet {
    /// Always spoken (a lookup, or anything whose result needs saying).
    #[default]
    Never,
    /// Always a chirp: the card, widget or later announcement is the reply.
    Always,
    /// A chirp only for these actions.
    Only(Vec<String>),
    /// A chirp for every action but these.
    Except(Vec<String>),
}

impl Quiet {
    pub fn only(actions: &[&str]) -> Self {
        Self::Only(actions.iter().map(|a| a.to_string()).collect())
    }
    pub fn except(actions: &[&str]) -> Self {
        Self::Except(actions.iter().map(|a| a.to_string()).collect())
    }
    pub fn of(&self, args: &Value) -> bool {
        let action = args["action"].as_str().unwrap_or("now");
        match self {
            Self::Never => false,
            Self::Always => true,
            Self::Only(list) => list.iter().any(|a| a == action),
            Self::Except(list) => !list.iter().any(|a| a == action),
        }
    }
}

/// One tool a plugin offers.
#[derive(Debug, Clone)]
pub struct Tool {
    /// `{"type":"function","function":{"name", "description", "parameters"}}`, as the model sees it.
    pub spec: Value,
    pub quiet: Quiet,
    /// It looks something up: the round after it must be heard, since that's the answer.
    pub lookup: bool,
    phrases: Vec<String>,
    /// Offered to the model. A tool that isn't is for rules.toml only (e.g. `media`, the bare
    /// "pause" that means whatever is playing).
    pub offered: bool,
    /// Where it sits in her offer: right after this tool (see `agent::OFFER_ORDER`). Unset: last.
    pub after: Option<&'static str>,
}

impl Tool {
    pub fn new(spec: Value) -> Self {
        Self { spec, quiet: Quiet::Never, lookup: false, offered: true, phrases: Vec::new(), after: None }
    }
    /// Offer it right after `tool`, for a plugin outside this repo whose tools the evals were
    /// tuned with in a particular place.
    #[cfg_attr(not(household), allow(dead_code))] // for household plugins
    pub fn after(mut self, tool: &'static str) -> Self {
        self.after = Some(tool);
        self
    }
    /// Example requests for this tool. These inform routing while its tool schema controls arguments.
    pub fn phrases(mut self, phrases: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        self.phrases = phrases.into_iter().filter_map(|p| {
            let phrase = p.as_ref().trim();
            (!phrase.is_empty() && phrase.len() <= 96 && !phrase.chars().any(char::is_control))
                .then(|| phrase.to_string())
        }).take(8).collect();
        self
    }
    pub fn model_spec(mut self) -> Value {
        if !self.phrases.is_empty() {
            let description = self.spec["function"]["description"].as_str().unwrap_or_default();
            self.spec["function"]["description"] =
                serde_json::json!(format!("{description} Example voice requests: {}.", self.phrases.join("; ")));
        }
        self.spec
    }
    pub fn quiet(mut self, quiet: Quiet) -> Self {
        self.quiet = quiet;
        self
    }
    pub fn lookup(mut self) -> Self {
        self.lookup = true;
        self
    }
    pub fn rules_only(mut self) -> Self {
        self.offered = false;
        self
    }
    pub fn name(&self) -> &str {
        self.spec["function"]["name"].as_str().unwrap_or_default()
    }
}

/// A widget a plugin keeps on the glass, as she names it.
#[derive(Debug, Clone)]
pub struct WidgetName {
    /// Its full id: `sender/<source>/<id>`.
    pub id: String,
    /// What she calls it in a list ("music").
    pub spoken: String,
    /// What she calls it in a sentence ("the music widget").
    pub label: String,
    /// What he may call it ("music", "sonos", "now playing").
    pub aliases: Vec<String>,
}

/// What a plugin's background work gets at startup.
#[derive(Clone)]
pub struct Host {
    pub cfg: Config,
    pub widgets: crate::widgets::Widgets,
    pub art: crate::art::Art,
}

pub trait Plugin: Send + Sync {
    /// Its name in `[plugins] disabled`, abilities.toml's `plugin = ...` and the logs.
    fn name(&self) -> &str;

    /// The tools it offers. Asked every turn, so a plugin whose tools come and go (an MCP server
    /// that reconnects) is always current.
    fn tools(&self) -> Vec<Tool> {
        Vec::new()
    }

    /// Runs one of its tools for this turn. `turn` is the turn's tool runner: the hub, widgets,
    /// art and weather settings it acts on, and `turn.dispatch` to run another tool. The result
    /// goes back to the model (or is spoken, from a rule); failures start with "error".
    fn call<'a>(&'a self, turn: &'a Tools, tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        let _ = (turn, args);
        Box::pin(async move { format!("error: {} has no tool named {tool}", self.name()) })
    }

    /// Starts its background work: called once at startup, inside the runtime.
    fn start(&self, host: &Host) {
        let _ = host;
    }

    /// A paragraph for her tool rules (the system prompt), only while it's installed.
    fn prompt(&self) -> Option<String> {
        None
    }

    /// Words that, said without any tool being called, mean she should have acted (the
    /// end-of-turn nudge; see `agent::ACTION_HINTS`).
    fn action_hints(&self) -> Vec<String> {
        Vec::new()
    }

    /// Today's to-dos, for the morning brief.
    fn todos(&self) -> BoxFuture<'_, Option<Vec<String>>> {
        Box::pin(async { None })
    }

    /// Extra routes for the page (e.g. a cover image it serves). Public, like the page's assets:
    /// anything private belongs behind `/api`.
    fn routes(&self) -> Option<axum::Router> {
        None
    }

    /// Current names for speech. Return a cached snapshot without network or disk I/O.
    fn vocabulary(&self) -> Vec<crate::vocabulary::Entry> {
        Vec::new()
    }

    /// Its widgets, by the names he'll use for them.
    fn widget_names(&self) -> Vec<WidgetName> {
        Vec::new()
    }

    /// Paths it serves (`routes`) that a widget's picture may point at: the page loads pictures
    /// from glassd only, never from wherever a sender says.
    fn art_paths(&self) -> Vec<String> {
        Vec::new()
    }

    /// A message is about to go to the page (hub.send); a plugin with its own full-screen view
    /// can end it when something else goes full screen.
    fn display_sent(&self, msg: &Value) {
        let _ = msg;
    }

    /// The mirror is going to sleep (screen off).
    fn sleeping(&self) {}

    /// It has a view of its own on screen right now (a slideshow, say) that "close that" ends.
    fn holds_screen(&self) -> bool {
        false
    }

    /// Words that, in what he just said or what's on screen, bring all of its vocabulary into
    /// the transcription hint (not only the names he said): "roster" for a list of characters.
    fn vocabulary_cues(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Every plugin this mirror has, in the order they were installed.
#[derive(Default)]
pub struct Registry {
    plugins: Vec<Arc<dyn Plugin>>,
}

impl Registry {
    /// The built-ins this build has and the config doesn't disable, then the MCP servers it names.
    pub fn new(cfg: &Config, hermes: Option<crate::hermes::Hermes>) -> Self {
        let mut r = Self::default();
        for p in crate::plugins::builtin(cfg, hermes) {
            r.add(p, &cfg.plugins.disabled);
        }
        for server in &cfg.plugins.mcp {
            if server.name.trim().is_empty() {
                tracing::warn!("a [[plugins.mcp]] without a name is ignored");
                continue;
            }
            r.add(Arc::new(crate::mcp::McpPlugin::new(server.clone())), &cfg.plugins.disabled);
        }
        r
    }

    fn add(&mut self, p: Arc<dyn Plugin>, disabled: &[String]) {
        if disabled.iter().any(|d| d.eq_ignore_ascii_case(p.name())) {
            tracing::info!("plugin {} is disabled", p.name());
            return;
        }
        if self.plugins.iter().any(|q| q.name() == p.name()) {
            tracing::warn!("a second plugin named {} is ignored", p.name());
            return;
        }
        self.plugins.push(p);
    }

    pub fn has(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|p| p.name() == plugin)
    }

    /// Every tool, with the plugin it belongs to. A name a core tool or an earlier plugin already
    /// has is dropped: tools are looked up by name, so the first owner keeps it.
    pub fn tools(&self) -> Vec<(Arc<dyn Plugin>, Tool)> {
        let mut seen: Vec<String> = crate::agent::CORE_TOOLS.iter().map(|t| t.to_string()).collect();
        let mut out = Vec::new();
        for p in &self.plugins {
            for t in p.tools() {
                if seen.iter().any(|s| s == t.name()) {
                    tracing::warn!("plugin {}: tool {} is taken; ignored", p.name(), t.name());
                    continue;
                }
                seen.push(t.name().to_string());
                out.push((p.clone(), t));
            }
        }
        out
    }

    pub fn find(&self, tool: &str) -> Option<(Arc<dyn Plugin>, Tool)> {
        self.tools().into_iter().find(|(_, t)| t.name() == tool)
    }

    pub fn has_tool(&self, tool: &str) -> bool {
        self.find(tool).is_some()
    }

    pub fn prompts(&self) -> Vec<String> {
        self.plugins.iter().filter_map(|p| p.prompt()).collect()
    }

    pub fn action_hints(&self) -> Vec<String> {
        self.plugins.iter().flat_map(|p| p.action_hints()).collect()
    }

    /// The first plugin with a to-do list answers for the morning brief.
    pub async fn todos(&self) -> Option<Vec<String>> {
        for p in &self.plugins {
            if let Some(t) = p.todos().await {
                return Some(t);
            }
        }
        None
    }

    pub fn start(&self, host: &Host) {
        for p in &self.plugins {
            tracing::info!("plugin {}: starting", p.name());
            p.start(host);
        }
    }

    pub fn routes(&self) -> axum::Router {
        self.plugins.iter().filter_map(|p| p.routes()).fold(axum::Router::new(), axum::Router::merge)
    }

    pub fn vocabulary(&self) -> crate::vocabulary::Catalog {
        self.plugins.iter().map(|p| (p.name().into(), p.vocabulary())).filter(|(_, rows)| !rows.is_empty()).collect()
    }

    pub fn widget_names(&self) -> Vec<WidgetName> {
        self.plugins.iter().flat_map(|plugin| plugin.widget_names()).collect()
    }

    pub fn widget_name(&self, id: &str) -> Option<WidgetName> {
        self.plugins.iter().flat_map(|p| p.widget_names()).find(|w| w.id == id)
    }

    /// The widget he means by `said` ("music"), or by its own id.
    pub fn widget_alias(&self, said: &str) -> Option<String> {
        self.plugins
            .iter()
            .flat_map(|p| p.widget_names())
            .find(|w| w.id == said || w.aliases.iter().any(|a| a == said))
            .map(|w| w.id)
    }

    /// Whether `url` is a picture a plugin serves (`/sonos/art?card=...`).
    pub fn serves_art(&self, url: &str) -> bool {
        self.plugins.iter().flat_map(|p| p.art_paths()).any(|path| url.starts_with(&format!("{path}?")))
    }

    pub fn display_sent(&self, msg: &Value) {
        for p in &self.plugins {
            p.display_sent(msg);
        }
    }

    pub fn sleeping(&self) {
        for p in &self.plugins {
            p.sleeping();
        }
    }

    pub fn holds_screen(&self) -> bool {
        self.plugins.iter().any(|p| p.holds_screen())
    }

    /// Each plugin's vocabulary source (its name) with the words that bring it all in.
    pub fn vocabulary_cues(&self) -> Vec<(String, String)> {
        self.plugins.iter().flat_map(|p| p.vocabulary_cues().into_iter().map(|c| (p.name().to_string(), c))).collect()
    }
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// Installs the mirror's plugins; main does this once, before anything asks for them. Returns
/// false if something already did (the first one stays).
pub fn install(r: Registry) -> bool {
    REGISTRY.set(r).is_ok()
}

/// The installed plugins. Anything that asks before main installs them (tests, `glassd eval`)
/// gets this build's built-ins with default settings, which act on nothing until configured.
pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| Registry::new(&Config::default(), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quiet_decides_on_the_action_which_defaults_to_now() {
        assert!(!Quiet::except(&["now"]).of(&json!({})));
        assert!(Quiet::except(&["now"]).of(&json!({"action":"pause"})));
        assert!(Quiet::only(&["close"]).of(&json!({"action":"close"})));
        assert!(!Quiet::only(&["close"]).of(&json!({})));
        assert!(Quiet::Always.of(&json!({})));
        assert!(!Quiet::Never.of(&json!({"action":"pause"})));
    }

    struct Fake(&'static str, &'static str);
    impl Plugin for Fake {
        fn name(&self) -> &str {
            self.0
        }
        fn tools(&self) -> Vec<Tool> {
            vec![Tool::new(json!({"type":"function","function":{"name":self.1,"parameters":{}}}))]
        }
    }

    #[test]
    fn a_disabled_plugin_is_left_out_and_a_taken_name_keeps_its_first_owner() {
        let mut r = Registry::default();
        r.add(Arc::new(Fake("one", "ping")), &[]);
        r.add(Arc::new(Fake("two", "ping")), &[]);
        r.add(Arc::new(Fake("three", "pong")), &["Three".into()]);
        r.add(Arc::new(Fake("four", "set_timer")), &[]);
        assert!(r.has("one") && r.has("two") && !r.has("three"));
        let tools = r.tools();
        assert_eq!(tools.len(), 1, "ping once, pong disabled, set_timer is core");
        assert_eq!(tools[0].0.name(), "one");
    }
}
