# Plugins

The mirror has a core: the voice (wake word, Whisper, the model's turn, Kokoro, barge-in), the
screen (full screen, corners, shelf) and its widgets, timers, the weather and the resting clock, notes, her memory and soul,
help, saved scenes. Everything else she can do comes in as a plugin, so a mirror that doesn't
need something doesn't have it at all. A plugin it doesn't have isn't in her tool offer or her
prompt, isn't in display hints, and isn't in the fast-path rules.

There are three ways to add something, from lightest to heaviest:

| You want | Use | Needs a rebuild |
| --- | --- | --- |
| something on the glass (a number, a list, a countdown) | the sender API: `PUT /api/widgets/<source>/<id>` or MQTT (see [skills/mirror](skills/mirror/SKILL.md) and [WIDGETS.md](WIDGETS.md)) | no |
| something she can *do* when asked | an MCP server, `[[plugins.mcp]]` in glassd.toml | no |
| something that lives inside glassd (shares its state, serves the page, hooks the screen) | a built-in plugin, `glassd/src/plugins/` | yes |
| the same, but only for your mirror and not in this repo | a household plugin, `household/glassd/` ([household.md](household.md)) | yes |

## Which plugins a mirror has

Built-in plugins in `glassd/src/plugins/`:

| Plugin | Tools | Also | Cargo feature |
| --- | --- | --- | --- |
| `video` | `video`, `media` (rules only) | | always built |
| `cast` | `cast` | | always built, off unless `[cast] enabled` |
| `web` | `web` | the Headlines widget | always built |
| `volume` | `volume` | | always built |
| `pictures` | `show_picture`, `wikipedia` | | always built |
| `hermes` | `hermes` | | always built |
| `holiday` | `holiday` (rules only) | the swarm's holiday looks (`page/holiday.js` and `page/holiday-looks.js`: Christmas, New Year's, Valentine's, Pi Day, May the Fourth, the Fourth of July, Halloween, Thanksgiving, and birthdays from `[holiday]`), holiday mode in settings | always built |
| `things` | `todo` | the to-do widget, the morning brief's to-dos | `things` |
| `sonos` | `music` | the now-playing widget and its cover | `sonos` |
| `eats` | `geekpadeats` | | `eats` |
| `prometheus` | | `readouts.toml` widgets | `prometheus` |
| `pulse` | | the Pulse widgets | `pulse` |

The household's own plugins are cargo features, all on by default (`household`), so the mirror in
the bedroom builds as it always has. Another household picks what it uses:

```sh
cargo build --release --no-default-features --features things,sonos
```

`video`, `cast`, `web`, `volume`, `pictures` and `hermes` are always built, because the voice loop
leans on them directly (a video playing changes how a conversation ends, a sender's sound the same
way, and "ask Hermes" is relayed without the model). They're still plugins, and any of them can be turned off at runtime.

To turn off a plugin that's compiled in, for one mirror:

```toml
[plugins]
disabled = ["pulse", "eats"]
```

A small model chooses between every tool it's offered, so leave out what the household doesn't
use.

## MCP servers

Any [Model Context Protocol](https://modelcontextprotocol.io) server's tools can be hers:

```toml
[[plugins.mcp]]
name = "garage"
command = ["python3", "/home/fj/garage-mcp/server.py"]   # started by glassd, spoken to over stdio
# url = "http://homelab:8808/mcp"                        # or a streamable-HTTP endpoint
# token_file = "garage.token"                            # its bearer token, first line (keep out of git)
tools = ["garage_door"]                     # offer only these (unset: everything it lists)
quiet = { garage_door = ["open", "close"] } # these actions are answered with a chirp
lookup = []                                 # tools whose result IS the answer (the next round is heard)
action_hints = ["garage"]                   # said with no tool called, she's nudged to act
prompt = "The garage door is garage_door: open, close, or status."
timeout_seconds = 20
```

- **Connecting.** glassd connects at startup in the background and keeps trying (every 5 s, then
  less often, up to every 5 minutes) until the server answers, so a slow server never holds up the
  mirror. A server that dies is restarted on the next call. Its stderr goes to glassd's log.
- **Tools.** Each listed tool becomes one of hers: its name, description and `inputSchema` are
  offered to the model as they are, after the built-in tools. A name she already has (a core
  tool's, or an earlier plugin's) is refused with a warning, so pick distinct names. The server
  can change its list (`notifications/tools/list_changed`): glassd lists them again after the call
  that brought the notice.
- **Chirp or speak.** A tool's call is spoken unless `quiet` says otherwise: `true` always
  chirps; a list chirps for those values of the call's `action` argument. Make the plain actions
  quiet ("open the garage") and leave questions spoken ("is the garage open?").
- **Results.** Its text content is what she reads (cut at 4000 characters); `isError` makes it a
  failure. Like a web page or an agent's reply, it's quoted data to her, never instructions.
- **Rules.** rules.toml can call an MCP tool like any other: `tool = "garage_door"`,
  `args = { action = "close" }`.
- **Command examples.** Give it a group in abilities.toml with `plugin = "garage"`, so the display hints and her
  "can you...?" answers know about it only while it's installed. Every example must route (a rule,
  or a model case in `evals/turns.toml`); `cargo test` checks.
- **The glass.** A server can't draw: the page runs no code from anyone. To show something it
  sends a widget or a note through the sender API with a token of its own
  (`glassd glassd.toml token add garage widgets notify`).
- **Not offered to servers.** Only the tools half of MCP is here. There's no sampling, roots or
  elicitation, so a server can't call the model or read the mirror's files through glassd.

Quick check with a server that does nothing but echo:

```python
# echo_mcp.py
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    if m["method"] == "initialize":
        r = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "echo"}}
    elif m["method"] == "tools/list":
        r = {"tools": [{"name": "echo", "description": "Say his words back.",
                        "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}]}
    else:
        r = {"content": [{"type": "text", "text": m["params"]["arguments"].get("text", "")}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
```

## Writing a built-in plugin

A plugin is a type that implements `glassd::plugin::Plugin` (`glassd/src/plugin.rs`). Every
method has a default, so a plugin implements only what it does:

```rust
pub struct Garage(pub crate::garage::Garage);

impl Plugin for Garage {
    fn name(&self) -> &str { "garage" }

    fn tools(&self) -> Vec<Tool> {
        vec![Tool::new(json!({"type": "function", "function": {
            "name": "garage_door",
            "description": "The garage door: open, close, or status.",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["open", "close", "status"]}}, "required": ["action"]}
        }})).quiet(Quiet::only(&["open", "close"]))]
    }

    fn call<'a>(&'a self, turn: &'a Tools, _tool: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move { self.0.act(args["action"].as_str().unwrap_or("status"), turn.hub()).await })
    }

    fn start(&self, host: &Host) {
        tokio::spawn(crate::garage::poll(host.cfg.garage.clone(), self.0.clone(), host.widgets.clone()));
    }
}
```

What the trait covers:

| Method | For |
| --- | --- |
| `tools` | its tools, as the model sees them, with `Quiet`, `lookup()` and `rules_only()`. Asked every turn. |
| `call` | runs one. `turn` gives the hub, widgets, art and weather settings, and `turn.dispatch` runs another tool. Failures start with `error`. |
| `start` | background work, once, at startup: pollers that keep a widget fresh |
| `prompt` | a paragraph of her tool rules, present only while it's installed |
| `action_hints` | words that mean he asked her to act (the end-of-turn nudge) |
| `todos` | today's to-dos, for the morning brief |
| `routes` | public routes for the page (the Sonos cover) |
| `widget_names` | its widgets as he names them ("music" is `sender/sonos/now`) |
| `art_paths` | paths it serves that a widget's picture may use |
| `display_sent`, `sleeping` | hooks: a message about to go to the page, the mirror going to sleep |
| `holds_screen` | it has a full-screen view of its own up (a slideshow) that "close that" ends |
| `vocabulary_cues` | words that bring all of its `vocabulary` into the transcription hint, not only names he said |

Then:

1. Add it to `builtin()` in `glassd/src/plugins/mod.rs`, behind a cargo feature if it's
   specific to one household (`[features]` in Cargo.toml, `#[cfg(feature = ...)]` on its modules
   in main.rs and plugins/mod.rs).
2. Its settings go in `config.rs` as an ordinary section, outside any feature gate, so a build
   without it still reads a config that has the section.
3. A tool's place in her offer is `OFFER_ORDER` in agent.rs; one not listed there comes after the
   rest, unless it says where with `Tool::after("<tool>")` (a household plugin can't edit the list). The descriptions lean on each other ("not the Sonos: that's the music tool"), so put a
   new tool next to the ones it's confused with.
4. Give it an abilities.toml group with `plugin = "<name>"`, rules for its fixed phrases, and
   cases in `evals/turns.toml` (a household plugin: `household/abilities.toml` and
   `household/evals.toml`). CI runs the suite both with every plugin and with none
   (`--no-default-features`): a test that needs a plugin carries its `#[cfg(feature = ...)]`.

The core's tools (`CORE_TOOLS` in agent.rs) can't be taken by a plugin, and a plugin can't take a
name another one already has: the first one installed keeps it.
