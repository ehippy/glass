# glass

A smart mirror whose face is a swarm of GPU particles.

- **`pixels.html`**: the display. One WebGL2 page: particle scenes (orb, voice ring, clock,
  weather and timers), sound-reactive motion, captions. Its code is the files in `page/`, which
  it loads in order and which share one scope. Opened on its own it runs a demo loop;
  served by glassd it follows the assistant live, and rests on the dim clock if glassd goes away.
- **`glassd/`**: the Rust daemon behind it: mic and speaker with echo cancellation, a voice
  assistant (Whisper -> local LLM with tools -> Kokoro), and the WebSocket feed the page draws
  from. See [glassd/README.md](glassd/README.md).
- **[PLUGINS.md](PLUGINS.md)**: what's core and what's a plugin, the cargo features that pick the
  household's integrations, and adding tools from any MCP server with a few lines of glassd.toml.
- **`skills/mirror/`**: a skill for other agents: when and how to leave notes on the mirror and
  drive its display. For Claude Code: `ln -s ~/Projects/glass/skills/mirror ~/.claude/skills/mirror`.
- **`hooks/claude_mirror.py`**: Claude Code hook that puts a note up when a session needs you.
- **Casting**: with `[cast] enabled` the mirror is an AirPlay receiver — a phone's screen, a handed-over
  video, or its music, over the glass, with a code on the glass the first time each device asks.
  [CAST.md](CAST.md) is the design and why Chromecast is a different kind of problem;
  `tools/glass-cast.sh --install` puts it on a Pi.
- **`tools/fxshot.mjs`**: drives the page in headless Chrome and saves screenshots
  (`node tools/fxshot.mjs <url> tools/fx-steps.json <outdir>` walks through every effect below).


## Ghost portrait

Say **“summon the ghost”** or **“show yourself”** after the wake word.
While she’s visible, **“dismiss the ghost”** or **“dismiss her”** folds her back into the orb.

Open [the standalone portrait](pixels.html?scene=ghost&live=0&kiosk=1&glitch=0)
or press **9** in the demo. Offline, her 18-second loop simulates a conversation. The regular demo loop stays unchanged. On a connected
display, send `{"t":"show","scene":"ghost"}` through `/api/display`. She turns
forward while listening and looks aside while thinking. The eyes move first,
then the head and shoulders. The rib cage expands with each breath. A fine
golden halo responds to speech. The jaw follows voice level, and
caption timing approximates lip shapes. The [CC0 MakeHuman character](tools/portrait/README.md)
uses six facial controls, a skinned head and torso, and a separate hair mesh.
The particles follow the same model as the shaded portrait.

## What the swarm shows

Besides one element per state (orb listening, spinning ring thinking, voice ring speaking):

- **Messages travel.** Asking an agent something sends a knot of particles in the agent's color to
  their side of the screen. It lands with a flash when they acknowledge it, drifts on when
  unconfirmed, and falls back to her when they're away. Their reply streams in from the same side
  and gathers into her ring as she reads it.
- **Your words go in.** What you said appears briefly in particles and flows into her.
- **Notes arrive from their sender** and an urgent one lands with a shockwave; "got it" sweeps a
  note away as dust.
- **Timers ring:** a ring bursts out around "Done!" and wobbles like a struck bell.
- **She shows she's staying out of it:** for overheard talk, her ring lifts off and drifts away.
- **Talking over her** collapses her ring; **a laugh** bounces it; the **thinking ring opens up**
  the moment the model's first words arrive.
- **The resting clock** breathes slowly, has a spark orbiting it as a second hand, and has the
  weather behind it: rain streaks, snow, layered fog or cloud, motes when it's clear, drifting
  with the real wind, and lightning flickers in a storm. It all dims through the evening, stays
  low overnight and brightens with a slow sunrise.
- **When glassd restarts,** everything scatters to dust and reassembles.

Effects use a reserved slice of the particles (flag 6) that the page places and launches directly;
`__mirror.advance(seconds)` runs the simulation in fixed steps for testing.

```sh
cd glassd && cargo run -- glassd.toml   # then open http://localhost:8000
```

## How a change gets tested and shipped

- **CI** (`.github/workflows/ci.yml`) runs glassd's suite in a Debian trixie container on an
  arm64 runner, the same image and architecture `tools/pi-build.sh` uses to build the mirror's
  binary, twice: once in the configured zone and once in `UTC`, because an agenda that only works
  on a machine already set to the right zone isn't fixed. `page` covers the JS, `configs, docs,
  scripts` validates config and scripts, and a nightly adds the release build. CI holds no secrets
  and has no route to any mirror: green means the tests pass, never that anything went live.
- **`tools/glass-deploy.sh`** puts `main` on the mirror (`GLASS_HOST`, default `fj@glass-pi.local`):
  only what changed since the last deploy, never a `--delete` mirror, because the Pi keeps its own
  tokens, notes, widget preferences and wake clips beside the repo's files. glassd is rebuilt off
  the Pi with `tools/pi-build.sh` (Docker, arm64) only when its Rust changed. The commit it copied
  is kept on the Pi in `~/glass/.deployed`.
- **A household's own files** (its hosts and models, private plugins, its agents' skills) live in a
  checkout of their own at `household/`, which this repo ignores. glassd builds them in and lays
  their settings over `glassd.toml` when they're there; see [household.md](household.md).
