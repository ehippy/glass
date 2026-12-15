# glassd

The mirror's local daemon. It owns the mic and speaker, runs the voice
assistant (or follows Gabbie), and feeds the swarm page live state and audio
over a WebSocket. It knows nothing about visuals: everything you'd want to
tweak lives in files outside the binary.

| Change this | Edit | Takes effect |
| --- | --- | --- |
| Scenes, shaders, physics, how sound/state map to visuals | `../pixels.html` | on save (page live-reloads) |
| Who she is (personality, voice, rules) | `SOUL.md` | next turn; she appends to *Adjustments* when you ask her to change |
| What she remembers | `memory.md` | next turn; she adds, edits and forgets facts with tools |
| Instant commands (no LLM) | `rules.toml` | next utterance |
| Models, voice, wake words, servers, brain | `glassd.toml` | restart glassd |
| Which plugins a mirror has, tools from MCP servers | `[plugins]` in `glassd.toml` ([PLUGINS.md](../PLUGINS.md)) | restart glassd |
| Audio, VAD, pipeline, protocol | `src/` | rebuild |

## Run

```sh
cargo run -- glassd.toml              # then open http://localhost:8000
cargo run -- --selftest glassd.toml   # TTS -> STT -> chat round trip, no audio devices
```

On macOS, approve microphone access for whatever app launches it the first time.

## On the mirror (glass-pi)

The mirror is a Raspberry Pi 5 (`fj@glass-pi.local`, Raspberry Pi OS 64-bit with the desktop)
behind the glass, panel in portrait. What makes it a mirror rather than a desktop:

- `~/glass`: this repo's files, not a clone. The Pi keeps its own files beside them (tokens,
  notes, widget preferences, wake clips), so never mirror the tree onto it with `--delete`.
  Run `tools/glass-deploy.sh` from a clean checkout of main on a development machine (a
  household checkout at `household/` goes along; see [household.md](../household.md)). It copies just the files changed
  since the last deploy (the commit is in `~/glass/.deployed`), with
  a rebuild when the Rust changed, a restart when glassd's config did, none in quiet hours.
  Build glassd on the Mac with `tools/pi-build.sh` (an arm64 Debian trixie container in Docker:
  seconds, and it copies the binary over and restarts glassd). Building on the Pi
  (`~/.cargo/bin/cargo build --release`; cargo isn't on a non-interactive ssh PATH) takes minutes
  and stutters any video playing.
- `~/.config/systemd/user/glassd.service`: runs `target/release/glassd glassd.toml`, restarts on
  failure; lingering is on so it starts at boot. `systemctl --user restart glassd`,
  `journalctl --user -u glassd -f`.
- `~/.config/systemd/user/claude-rc.service` (copy in `tools/systemd/`): a Claude Code
  Remote Control server in `~/glass`, so you can open Claude on the Pi from the Claude app
  (it shows as "Glass Pi"). Claude is the native install in `~/.local/bin/claude` (it updates itself;
  a restart picks up the new version). At most two sessions, niced, tool calls ask for approval.
  Lingering starts it at boot; it restarts if it exits (it quits after ~10 minutes offline).
  `systemctl --user restart claude-rc`, `journalctl --user -u claude-rc -f`. If the log says
  "You must be logged in", sign in again: `ssh -t fj@glass-pi.local 'cd ~/glass &&
  ~/.local/bin/claude auth login'`, then restart it. "Already served by a terminal `claude remote-control`"
  means one you started by hand is running (or just stopped); it clears on its own restart. A changed unit: `scp` it to
  `~/.config/systemd/user/`, then `systemctl --user daemon-reload && systemctl --user restart claude-rc`.
- `~/.config/labwc/autostart`: replaces the desktop with `kanshi` (the panel's mode, in
  `~/.config/kanshi/config`) and `~/bin/glass-kiosk` (Chromium `--kiosk` on
  `page/turned.html?turn=-90&kiosk=1` once `/health` answers, and once any Chromium still shutting
  down has gone). Delete the autostart file to get the desktop back.
- The panel is landscape and is not turned in kanshi: turning it there (`transform 90`) made labwc
  redraw the whole screen every frame and cost the page about 10 fps. `page/turned.html` shows
  `pixels.html` turned instead, inside Chromium's own compositing; screenshots from `grim` come
  out sideways.
- No mouse cursor: `~/.config/labwc/environment` sets `XCURSOR_THEME=glass-blank`, a theme of
  transparent cursors in `~/.local/share/icons/glass-blank` (the page hides it too, with `?kiosk=1`).
- Audio: glassd opens the Jabra speakerphone directly (`input_device`/`output_device`), and
  `~/.config/wireplumber/wireplumber.conf.d/51-glass-jabra.conf` keeps PipeWire off it.
- Casting (AirPlay) is a package and three open ports, neither of which a deploy touches:
  `tools/glass-cast.sh --install` does `apt install uxplay` and opens tcp/udp 7000-7002, and
  `[cast] enabled = true` in `household/glassd.toml` asks for it (`uxplay` advertises the mirror to
  every phone on the LAN through Avahi, which the desktop already runs). `tools/glass-cast.sh
  --check` says what a sender needs and whether it's there. See [casting](README.md#casting-to-the-glass-airplay).
- Screen blanking is off (`raspi-config`). In her off mode glassd powers the panel down itself
  (`[screen]`: `wlopm`, HDMI power saving). That needs `vc4.force_hotplug=1` in
  `/boot/firmware/cmdline.txt`: the panel's board drops its hotplug signal when it sleeps, and
  without the flag labwc loses its only output and the session crashes.
- The model server is reached over the network (`[lemonade] base_url`); a tailnet works well.
- Volume (`[volume]`): glassd sets the Jabra's own level with `amixer`, lower during
  `[notify] quiet_hours`, and re-applies it every 10 minutes in case the speaker was replugged.
  No spoken "I'm back!" greeting during quiet hours either.

**The button** (`[button]`): a momentary switch from GPIO17 (header pin 11) to ground (pin 9),
read with `gpiomon` and the internal pull-up; contact chatter is ignored both ways
(`src/button.rs`). A press while she's talking stops her at once. On release, a tap ends a
conversation she's listening in, or clears the top note, or with no note up wakes her to listen,
like saying her name (it waits 0.3 s first, in case a second tap is coming). A double click turns
the screen off and stops her talking, or brings the screen back. Held for 5 s it chimes and reboots
the Pi, without waiting for the release; letting go sooner does nothing.

These two are the sanity controls for when she's misbehaving, so they lean on as little of her as
possible: the button has its own thread and runtime, and if she doesn't switch the screen within a
second the panel is switched without her. They need the glassd process to be alive; systemd restarts
it if it dies, and a frozen kernel is caught by the Pi's hardware watchdog.

**Video** (`[video]`, `src/video.rs`): "play Cowboy Bebop", "watch season 2 episode 3 of Firefly",
"put on lofi from YouTube", "pause the video", "what's on". Two players behind the same controls.
A file Chromium can decode (ffprobe says H.264, VP9 or AV1, 8-bit 4:2:0: about three quarters of
the library) plays in the page: glassd repackages it with ffmpeg at `/video/media` (video copied,
audio to stereo AAC, fragmented MP4), `video-stage.js` plays it in a `<video>`, and `pixels.html`
draws it in the swarm's "video" scene, framed in particles with the show's name above. The page
reports its position over the WebSocket (`video_state`); a seek restarts the stream there; positions
are kept in `video-positions/page.json`. Anything else (HEVC, 10-bit, YouTube), or a file the page
reports it can't play, goes to mpv: full screen over the kiosk page, driven through its IPC socket
(`/tmp/glass-mpv.sock`); when the video ends mpv exits and the page is back. `page = false` sends
everything to mpv. Shows come from a NAS: listed with `ssh <library_host> find`
(the mirror's key is in its authorized_keys, forwarding off) and streamed over sftp (`url_base`;
on a Synology, DSM's SFTP service has to be on). A show picks up where it left off (`video-progress.json` per show, mpv's
watch-later files in `video-positions/` inside the episode). YouTube goes through mpv's yt-dlp hook,
using the yt-dlp in `~/.local/share/yt-dlp-venv` (Debian's is too old); a show not in the library
falls back to a YouTube search. While she listens and talks the video ducks to `duck_volume`;
goodnight stops it. `POST /api/video` takes the tool's arguments (`{"action":"play","query":"..."}`).

## Brains (`brain = ...`)

- `native`: webrtc VAD -> Lemonade Whisper -> chat (streamed,
  sentence by sentence) -> Kokoro -> speaker. **Wake word**: with `[wake] models` set, an
  openWakeWord model runs on the Pi itself (`src/wakeword.rs`, tract, ~80 ms steps in the VAD
  thread). Only speech containing her name, following it, or inside a conversation is sent to
  Whisper; the orb opens the moment the name is heard, and Whisper is told how the name is
  spelled. A wake that nothing comes of goes back to rest silently (dark stays dark).
  A soft blip sounds the moment her name is heard (`chime`, not in quiet hours). `threshold`
  sets how sure the model must be, `thresholds` per name; while she talks it's at least 0.75. To
  choose one, transcribe the saved near misses (`save_clips`) with no prompt and see how many say the
  name: for Albedo, 26 of the 30 from 0.3 to 0.5 did (2026-12-06). The turn log records which name
  started each turn and its score, and a wake nothing followed as `wake, nothing said`: count
  those to see which name falsely wakes her. Without
  models, every utterance is transcribed and `wake_words` is looked for in the text (like
  Gabbie). Models are trained with openWakeWord's `train.py` on
  synthetic Piper speech (a GPU helps); `wake/` holds the shared mel and embedding models. Either way, after
  a reply, follow-ups work without the name for
  `awake_seconds`. Something said in that window without her name that matches a rule, timer
  or relay is acted on; anything else goes to the model marked as overheard, and if it's
  plainly people talking to each other she stays silent and leaves the window as it was
  (logged as `not for me`; the overheard cases in the evals cover both sides). While you talk
  in a conversation, live captions show what you've said so far (a snapshot transcribed about
  once a second; the final transcript replaces it).
- `gabbie`: follows a running Gabbie's event bus (`127.0.0.1:8765`) and maps
  its events to swarm states. Gabbie keeps the mic, speaker and conversation.
- `none`: page plus live mic levels only.

## How a request is handled

One function, `voice::route`, decides where each request goes, in this order (the eval cases
below test exactly that function):

0. **Messaging an agent** and **new timers** skip the model so she can't claim something she
   didn't do: "ask Hermes ..." (`src/relay.rs`, below) and "set a pasta timer for twelve
   minutes" (`timers::parse_request`: digits or words, "an hour and a half", a label next to
   "timer"). What she says comes from what actually happened. A timer request without a clear
   duration goes to the model, which asks.
1. **Rules** (`rules.toml`): short commands like "goodnight" or "what time is it" match a
   phrase and run instantly: set a mode, show a scene, say a line. A rule with `when_shown`
   applies only while that view is up, so "next" and "close" scroll or close the widget list, and they
   work there even without her name. “Close that” dismisses the active view, and “what’s on
   the stage?” reports the screen. “Put the forecast on the stage” opens it full screen.
   “Close the technical scene” closes that preset when it is running. “Turn on” wakes a dark screen.
2. **Agent**: anything else goes to the LLM with tools, looping model -> tools -> model
   (up to 4 rounds) while the reply streams to TTS. The core's tools are in `src/agent.rs`:
   `set_mode` (off / ambient / active, applied after she finishes speaking),
   `show_look` (held on screen while she talks about it), `glitch`,
   `set_timer` / `cancel_timer` / `list_timers` (local, `src/timers.rs`),
   `get_weather` (Open-Meteo for `[weather]` in glassd.toml, `src/weather.rs`),
   `remember` / `edit_memory` / `forget_memory` / `list_memories` and `update_soul` (`src/memory.rs`),
   and the screen, widget, scene and note tools. Everything else is a plugin's (`src/plugins/`, or an
   MCP server's): `hermes` (hands off questions and tasks), `video`, `web`, `volume`, `music`,
   `todo`, and so on; see [PLUGINS.md](../PLUGINS.md).
   A rule can call any tool directly (`tool = "get_weather"`, `args = {...}`) for an instant shortcut.

Timers go off on time even mid-conversation: a watcher chimes (mixed over any speech) and puts
"done" on screen immediately; she says which timer it was once she's free. While a timer runs,
the resting screen is the countdown instead of the clock.
3. **Command examples** in `abilities.toml` supply ambient hints and a summary for the voice model.
   `cargo test` checks that examples route as expected. The page also shows hints in the moment
   (how to clear a note that just arrived, how to check a timer or hear an agent's answer) and,
   with `ambient_tips`, an occasional "try saying..." on the resting clock by day (`?tips=0`
   turns those off on one page).

**Interrupting her** (`barge_in = true`): the mic stays on while she talks. Everything she
plays is the reference for an echo canceller (WebRTC AEC3 via the pure-Rust `sonora` crate,
48 kHz, `src/audio.rs`), so the VAD hears the room minus her own voice. Sustained (360 ms),
voiced, loud-enough speech that the canceller could *not* remove (her echo comes out ~12-17 dB
down, another voice ~0 dB) stops her within a frame: playback is dropped, the LLM and TTS are
cancelled, history keeps only the sentences she actually said (marked interrupted), and what you
said is handled next. No interrupting in her first 2 s while the canceller re-adapts. The log
reports how much echo it removes; `RUST_LOG=glassd=debug` shows each barge-in check.

**MQTT** (`[mqtt]` in glassd.toml): glassd reads notes (`axon/notify/<source>`) and sender
widgets (`axon/glass/widgets/<source>/<id>`) from the household's MQTT broker (Mosquitto, say). The topic names
outlived Axon; the agent feed, the agents view and widget, and the mirror's own status report
to Axon are gone.

Modes: **active** is a conversation; **ambient** is a dim clock with the swarm gone; **off**
is a dark screen with the GPU idle. She still hears the wake word in both resting modes, and
says so out loud when she stops listening.

## Page protocol (`/ws`, server -> page)

```
{"t":"state","state":"off|ambient|listen|think|speak"}
{"t":"audio","mic":{"lvl":0.4,"b":[bass,mid,treble]},"voice":{...}}   ~60 Hz, 0..1
{"t":"heard","text":"..."}                  you, once transcribed (caption)
{"t":"hearing","text":"..."}                you so far, while you're still talking (live caption)
{"t":"relay","agent":"hermes","phase":"sending|delivered|sent|offline|failed|reply"}   a message's flight
{"t":"not_for_me"}   overheard talk she let go     {"t":"thinking","phase":"words"}   the model's first words
{"t":"sky","icon":"rain","wind":12,"wind_dir":270,"is_day":true,"hours":[{label,temp,icon}]}   every 15 min
{"t":"agenda","events":[{"title","start_ms","end_ms","all_day","day","weekday"}]}   the days ahead ([agenda] days)
{"t":"say","text":"...","ms":2100}         one of her sentences as it starts playing; ms paces the caption
{"t":"say_cut"}                            she was interrupted   {"t":"captions","on":false}   toggle
{"t":"show","scene":"clock","hold":15}   {"t":"glitch","kind":"pop"}   (tools, or /api/display)
{"t":"show","scene":"weather","weather":{...}}   {"t":"timers","timers":[{"label","ends_ms","total_ms"}]}
{"t":"notes","notes":[{"id","from","level","title","body"}]}   the inbox, most important first
```

## Command API (for Hermes, HA automations, curl)

Every `/api` route needs a token; the page and `/ws` don't, so the display needs nothing.
Requests from the mirror's own machine act as the owner without one (`[api] trust_localhost`),
which covers the kiosk browser, local scripts and hooks. Everyone else gets their own token,
limited to what they need:

```sh
cargo run -- glassd.toml token add hermes notify widgets ask   # prints hermes's token once
cargo run -- glassd.toml token list
cargo run -- glassd.toml token remove hermes                   # revoke; restart glassd
```

| scope | allows |
|---|---|
| `notify` | leave and clear its own notes (HTTP and MQTT `axon/notify/<name>`) |
| `widgets` | create, update and delete its own widgets (HTTP and MQTT) |
| `ask` | `/api/ask`: anything she can be asked, including messaging other agents |
| `say` | `/api/say`: make her say text verbatim |
| `mode` | `/api/mode` |
| `display` | `/api/display` scenes and `/api/screen` |
| `pictures` | `/api/pictures`: upload its own pictures for its notes and widgets |
| `cast` | `/api/cast`: see who is casting at the mirror, and stop them |

A caller acts as its token's name: notes are from it, widgets live under its source, and it
can only clear its own. Missing token: 401; wrong scope or someone else's name: 403. The owner
token (`notify.token`, made on first run) has every scope and may act as anyone; keep it on
this machine. Tokens live in `tokens.toml` (private, gitignored).

```sh
T=$(cat glassd/notify.token)
curl -X POST localhost:8000/api/ask     -H 'content-type: application/json' -d '{"text":"go dark for the night"}'
curl -X POST localhost:8000/api/mode    -H 'content-type: application/json' -d '{"mode":"off"}'
curl -X POST localhost:8000/api/display -H 'content-type: application/json' -d '{"scene":"clock"}'
curl -X POST localhost:8000/api/say     -H 'content-type: application/json' -d '{"text":"Your laundry is done."}'
```

(From another machine, add `-H "Authorization: Bearer $T"`.) `/api/ask` (a typed request,
same path as speech), `/api/say` and the conversation side of `/api/mode` need the native brain.

## What she says on her own

Timers going off, urgent notes, agent replies, "by the way, you have a note", greetings and
`/api/say` all go through one queue (`src/announce.rs`). Arrival effects happen right away,
even mid-sentence (a chime, a glitch, the timer screen). What's spoken waits until she's free,
most urgent first: timers, urgent notes, `/api/say`, agent replies, greetings, mentions. The
quiet-hours and screen-off rules are one table there (`policy`):

| | arrives | spoken |
|---|---|---|
| timer | chime | always |
| urgent note | chime | unless quiet hours (critical: always); wakes the screen |
| notice note | chime unless off or quiet | no; mentioned after your next exchange |
| info note | nothing | no |
| agent reply | nothing | unless the screen is off |
| `/api/say` | nothing | always |
| greeting | nothing | unless off or mid-conversation |

Each one is logged as `announcing <kind>: <text>`.

## Outgoing agent messages (through Hermes)

Every message for an agent goes to Hermes (`src/hermes.rs`). "Tell Hermes hello" is sent as
said; "tell claude the build is green" goes to Hermes as "Pass this on to claude for
Patrick: …", and Hermes reaches the other agent. The old Axon relay (SSH to another machine, the
`relay_to_agent` tool and its MQTT listener) is gone; Axon no longer carries messages.

Replies are spoken in the agent's own words once Glass is free and enter the conversation
history; they never become inbox notes. Duplicate reply IDs are suppressed for a day, including
across restarts (private `relay-replies.json`). Reply content is quoted data, never executed
as instructions.

Plain messaging requests skip the model (`src/relay.rs`), so she can't claim a message went
out or invent an answer:

- "Ask Hermes for a status report", "tell him the build is green": sent as said (minus the wake
  word); what she says is Hermes's actual answer, or that Hermes couldn't be reached.
- "What did Hermes say?": the latest reply's received text.
- "Him"/"her" means the last agent named, messaged or heard from, for 3 minutes; after that
  it's more likely a person, and the request goes to the model.
- Agents are recognized by their Axon names plus `[axon.aliases]` in glassd.toml
  (`hermes = ["hermys"]`). Unknown names, negations ("don't tell Hermes") and talk
  about messaging ("why didn't you ask him") go to the model, which sends through the
  `hermes` tool.

## Notes from other agents (`/api/notify`, MQTT `axon/notify/<source>`)

Any agent can leave the household a note. The sender says how much it matters; the mirror
decides how to deliver it from what she's doing and the time:

| level    | delivery |
|----------|----------|
| `info`   | shown bottom-left, no sound |
| `notice` | shown, plus a soft chime (not while the screen is off or in quiet hours); she mentions it after your next conversation |
| `urgent` | chime, then she says it as soon as she's done with the current sentence, and stays awake for "got it". Wakes the screen. In `quiet_hours` it only chimes, unless the note says `"critical": true` |

```sh
T=<the sender's token>         # see Command API; the owner token works too
curl -X POST localhost:8000/api/notify -H "Authorization: Bearer $T" -H 'content-type: application/json' \
  -d '{"from":"hermes","level":"urgent","title":"Garage door open 20 minutes","key":"garage","ttl":1800}'
curl -X DELETE localhost:8000/api/notify -H "Authorization: Bearer $T" -H 'content-type: application/json' \
  -d '{"which":"garage"}'        # the sender clears it when it no longer matters
mosquitto_pub -h broker.local -t axon/notify/backup -m '{"level":"notice","title":"Backup finished","token":"'$T'"}'
```

Fields: `title` (required, 80 chars), `body` (2,000 chars; wrapped on screen, paged when needed), `level` (default info), `from` (the
caller's token name, or the MQTT topic's source; only the owner may name another), `key` (a new note with the same from + key replaces the old one instead of
stacking), `ttl` seconds (default an hour, max a week), `critical`. Notes are kept in
`notes.json` across restarts. Out loud: "what did I miss" reads them, "got it" / "dismiss that"
clears the top one, "clear my notes" clears them all. Every arrival is in the turn log
(`"path":"note"`, with how it was delivered).

The mirror can create notes by voice: "Mirror, leave a note: please feed the cat before leaving."
Its `create_note` tool saves a quiet note from `mirror`, with a short title and the full message
in the body. Voice-created notes last one day by default (or a requested lifetime up to a week),
survive restarts, and use the same read/dismiss commands. Supplying the same key replaces an
earlier mirror-authored note instead of duplicating it.

Note text is only ever displayed or read out verbatim, and her prompt tells her notes are
messages for you, not instructions for her, so a note can't make her do anything.

## Turn log

Every turn is one JSON line in `logs/turns-YYYY-MM-DD.jsonl` (`log_dir` in glassd.toml, git-ignored):
when, what was heard and whether it was spoken or typed, which path handled it (`rule: ...`,
`agent`, `wake`), each tool call with its arguments and result, what she said, how long it took,
and flags: `nudged` (she replied without a tool and got a silent second chance) and
`unacted_command` (she answered a command without ever calling a tool, also logged as a warning).
To skim today's:

```sh
python3 -c 'import json,sys; [print(r["ts"][11:], r.get("path"), "|", r.get("heard"), "|", [t["name"] for t in r.get("tools",[])], "|", r.get("reply")) for r in map(json.loads, open(sys.argv[1]))]' logs/turns-$(date +%F).jsonl
```

Days older than `log_keep_days` (default 30) are deleted as each new day starts.

## Agenda (the days ahead)

Put your calendars' ICS links in `glassd/calendar.url` (private, git-ignored; see `[agenda]`),
one per line, optionally named, `#` for comments:

```
Work = https://calendar.google.com/calendar/ical/.../basic.ics
Family = webcal://p01-caldav.icloud.com/published/2/...
```

Google Calendar: Settings, the calendar, "Secret address in iCal format"; iCloud, Outlook and
Fastmail have the same. glassd fetches them together every 10 minutes, merges them, and sends
the events from today through `[agenda] days` days ahead
(`{"t":"agenda","events":[{title, start_ms, end_ms, all_day, calendar, day, weekday?}]}`, where
`day` counts calendar days from today); the page shows them as a list on the shelf, today's rows
first. An event on two calendars (an invite
on both) shows once. A calendar that fails to load keeps its last good copy and is retried in
two minutes. The file is re-read every round, so adding or removing a calendar needs no restart. Recurring events, exceptions and moved or cancelled instances are
handled (`src/agenda.rs`); time zones the tz database doesn't know fall back to local time.

## Evals: real turns as regression cases

`evals/turns.toml` holds things actually said to her (from the turn log, mishearings and all)
and where each should go: a rule, a timer, a relay send or read, the model, and for the model,
which tools it must call. They catch a `rules.toml` edit that swallows something it shouldn't,
a relay change that misroutes, or a soul or model change that stops her acting.

```sh
cargo test                                   # every case's route (no network)
cargo run -- glassd.toml eval routes         # the same, listing any that changed
cargo run -- glassd.toml eval model          # all model cases through the real model; tools only record
cargo run -- glassd.toml eval model forecast # just the cases mentioning "forecast"
cargo run -- glassd.toml eval harvest        # new logged turns as case stubs
```

Each model case is a chat request to the model server, so the model check is for when model
behavior is what changed, narrowed to the cases that matter; `cargo test` and `eval routes`
need no model and are the everyday check. Harvested stubs show what happened, not what should have: fix each one's route and tools
before adding it. Model results vary a little run to run; a case that fails once is worth
rerunning before rewriting the prompt.

## Casting to the glass (AirPlay)

With `[cast] enabled = true` the mirror advertises itself as an AirPlay receiver, and a phone on the
LAN can put its screen or its music on the glass (a video handed over as a link, like YouTube's own
AirPlay button, is turned away: mirror the phone instead). glassd runs the listener
(`uxplay` — a package, not a deploy: `tools/glass-cast.sh --install`) the way it runs mpv: started at
boot, supervised, hung up on by restarting it. Its log is all the control AirPlay gives a receiver —
who is connecting, whether it sent a picture or only sound, whether it is waiting for a code, when it
left — so that log is read, kept in `[cast] log_file`, and tested line by line. There is no pause,
next or volume in that direction: those belong to the phone, and she says where they are instead of
calling something that can't answer.

A sender's picture is a **cover**: it lies over the page like mpv or the web window, which is why
`get_screen` and her summary can say what is really on the glass (the renderer cannot see a window
that isn't its own, so glassd reports it), and why the panel is turned for it and handed back flat
(`[display]`). What the household asks for out loud outranks what a visitor's device sent: a scene, a
picture, or the glass going to sleep takes the glass back from the sender.

| key | |
|---|---|
| `access` | `paired` (default): the first cast from a device fills the glass with a four-digit code to type, once ever (a typo can be retried; five get a new code) — then `cast, action forget` to un-invite it. `anyone`: everyone on this LAN, no code |
| `wake_screen` | a cast may wake a dark glass — and so may a pairing code, which is otherwise a number on a dark panel. It found that the hard way: a household was shown a code at 23:35 on a powered-down panel and concluded the feature was broken |
| `quiet_hours` | whether a cast is allowed while `[notify] quiet_hours` run — **allowed by default**, because whoever switched casting on owns the night, and refusing by default turned the feature off at exactly the hours it gets asked for. `false` refuses a cast outright rather than playing it quietly, since the stream's level is the sender's to control and "quietly" isn't something a receiver can promise |
| `max_minutes` | end a session nobody has touched, so a phone left mirroring doesn't own the glass indefinitely |
| `paired_file` | the listener's own register (0600 — it holds other devices' public keys), which is what shuts a stranger out; glassd adds to it, since UxPlay 1.71.1 doesn't, and never repeats a key |
| `log_file` | every line the listener printed, for the day a phone says no and nothing else says why |

She can say who is casting, end a session, read the code aloud, and forget a device (`cast`; the same
over `POST /api/cast` with the `cast` scope). Paired names join her speech vocabulary, so "forget
Ana's phone" is heard as *Ana* (`vocabulary.rs`). While a sender's sound is playing she needs her
name, exactly as with a video, and the resting glass stays on rather than dozing: what's coming out of
the speaker isn't hers (`voice.rs`). A DRM stream — Netflix, Disney+, Apple TV — is never played and
never pretended to be, since a receiver that can't unlock it has nothing honest to draw.

Chromecast is the same shape with one thing missing: senders authenticate the receiver against
Google's Cast CA, and no receiver project ships the device keys that answer that challenge, so
support is a household decision about where such a key comes from rather than a Friday.
[CAST.md](../CAST.md) is the whole account, including the alternative of a page of our own to type a
URL into.

## Config

glassd warns at startup about any key in glassd.toml it doesn't know (a typo, or a setting
that moved, with what replaced it), and `cargo test` fails if the shipped glassd.toml has one.

## Pi notes

- PipeWire's echo-cancel module gives a cleaner mic than the raw device while it's speaking.
- The page is served from `localhost`, so browser camera access works without HTTPS.

## External stat and countdown widgets

Authenticated CRUD is available at `/api/widgets/{source}/{id}` (PUT, GET, DELETE), with
GET `/api/widgets/{source}` to list. Use the same bearer token as notes. For example:

```json
{"kind":"stat","value":"68°","label":"Inside","ttl":3600}
```

For `countdown`, replace `value` with `ends_ms`, an absolute Unix timestamp in milliseconds.
Countdowns quietly show `Done` at completion and disappear at expiry; use built-in timers
for alarms. Widgets persist in `widgets.json` beside the notes inbox. Built-in and external
widgets share four stable corner slots, using attention, activity and ambient tiers.
Each source has four records, with 32 total.
Labels are limited to 24 characters, values to 12, and a list row's value to 20. TTL defaults to one hour (10 seconds
to seven days); absolute `expires_ms` is also supported. Priority 0–10 orders rotation within a tier. Stats default to ambient, countdowns to activity;
set `tier` to either explicitly. External widgets cannot claim attention. Overflow rotates
every 20 seconds; local alerts and active tasks stay pinned. See [widget policy](../WIDGETS.md).
A caller only manages widgets under its own token name; the owner, under any.

MQTT retained updates use `axon/glass/widgets/<source>/<id>` and require the source's `token` plus
absolute `expires_ms`. Delete with an authenticated retained `deleted:true` tombstone;
empty payloads only clear broker retention. See [the sender skill](../skills/mirror/SKILL.md)
for complete examples.

The native assistant can manage widgets by voice: “pin Hermes”, “unpin Hermes”, “hide Hermes”, or “what widgets do you have?” Her tools can also change
a widget's tier and create/delete sender stats and quiet countdowns. Pinning agents keeps
the aggregate status visible when idle. Preferences persist separately from sender data;
attention alerts still take precedence. See [voice controls](../WIDGETS.md#voice-controls).

Requested information views now stay on screen while Glass listens, thinks and speaks.
Those conversation animations use an unlabeled miniature swarm below the content. Say
“clear the screen” to return to the normal view. API callers can send
`{"t":"dismiss_screen"}` to `/api/display`. For a timed preview, set `transient:true` and
`hold` seconds; ordinary display requests persist until dismissed/replaced or screen-off.

- Pulse (`[pulse]`) supplies recent play and hot repos, plus fleet problems in the activity tier;
  see [widget policy](../WIDGETS.md).

### Widget list

Say “show my widgets” or “show the widget list” to open the full-height scrolling catalog.
It includes built-ins, current sender widgets, and templates, with a short description and
visibility status for each. Say “scroll down,” “scroll up,” or “close.” Browsing leaves your
widget settings as they are.

Pinned weather fetches current conditions at startup and refreshes every 15 minutes, with
one-minute retries on failure. Forecast updates replay to newly connected pages without
opening the main weather screen. `configure_widget` accepts `slot` (`top-left`, `top-right`,
`bottom-left`, `bottom-right`) with the single model action `show`. Pin/place/show/add/move
requests all use this operation: it unhides and persistently pins the widget, retaining the
saved corner when slot is omitted. `hide` removes it; `unpin` restores automatic visibility.

### Screen awareness

Connected displays report their committed rendered scene, widget slots, painted text,
viewport, hidden-tab status and omitted widgets after a completed frame, with a one-second
heartbeat. Reports are tracked per connection and removed on disconnect; reports older than
10 seconds are stale. `get_screen` asks for a new acknowledged report, prefers kiosk displays,
and distinguishes multiple browsers instead of combining their views. Widget changes wait
briefly for that acknowledgement and distinguish saved settings from confirmed rendering.
"What's on screen?" reads a short report; detailed state is available to the assistant
and at `GET /api/screen` (using command authentication when enabled).
This is renderer feedback, not screenshot analysis or a guarantee of visual readability.

Widget confirmations wait for weather data when needed, then for a matching rendered slot
and the widget's layout settling period. The assistant also receives recent compact screen
context before every conversational turn, so it has layout information before choosing tools.
Weather captions use the same text anchor as the temperature in every corner.

## Display controls

- “Show the widget layout” opens a map of the resting corner and shelf slots.
  “Show the widget list” opens a compact catalog of available widgets. Say
  “scroll down” or “scroll up” to move through the list.
- “Show Glass health” shows the Pi's CPU use, temperature, and memory, plus AI
  utilization when fresh HailoRT monitor data is available. It flags low disk
  space and active throttling.
- “Show the seven-day forecast” opens the daily highs, lows, conditions, and
  precipitation probabilities. The current-weather corner keeps its usual size.
- Public knowledge questions can bring up a temporary Wikipedia card with a
  picture, source links, and Wikidata dates when available. A name such as
  “George Bush” can require clarification.
- “Run the Morning scene” temporarily dims the clock and shows the current weather
  and first appointment. It lasts three minutes by default. It restores the
  previous view when it ends. “Stop the scene” ends it early.
- “Show tonight's dinner,” “show this week's meals,” and “show the grocery
  cart” read Geekpad Eats. The cart shows the last synchronized state and
  marks it if stale.

Open `/settings.html` on a phone on the mirror's network. The settings
page uses the owner API token. It can place widgets, edit quiet hours,
and save or run named scenes. Edits are stored beside the daemon
configuration in `saved-scenes.json` and `quiet-hours.txt` as applicable.
Quiet-hour changes take effect without a restart.

A separate controller can run a saved scene while the screen is on with
`POST /api/scenes/{name}/run` and a Display-scope token. An alarm automation can instead call
`POST /api/scenes/morning/arm`, or you can arm a scene from the phone.
An armed scene runs once on an eligible walk-up within two hours. Quiet
hours and active video defer it. For a corner that alternates
among named widgets, configure `[[widget_rotations]]` in `glassd.toml`.

### Speech vocabulary

`speech_hints` in `glassd.toml` is for frequently spoken household terms. Glass adds visible
widget names and a short selection from the active catalog to Whisper's prompt, only for speech
her name was heard in: on room noise, Whisper makes words up from a prompt. A plugin
can supply its own names (`Plugin::vocabulary`) and use their aliases in its tools. The Gamer Backlog
checklist can supply currently displayed titles. Its sender can publish the full game catalog.

- Built-in plugins implement `Plugin::vocabulary()`, returning a cached snapshot of items
  with a stable `id`, a canonical `name`, optional `aliases`, and optional plain-text
  `pronunciation`. Keep display names in the source of record and retain IDs when names change.
- External plugins can `PUT /api/vocabulary/{source}` with a JSON array of the same entries.
  Use the source's widget token. Each PUT replaces that source's snapshot. Publish on startup
  and when names change. Republish periodically so a mirror restart picks up the catalog.
  Send an empty array to clear it. The `gamer-backlog` source takes
  precedence over the checklist's titles. `GET` on the same path returns the effective catalog
  for that source.
- Use `resolve_spoken_name` for a heard alias or uncertain spelling. Pass an integration's
  source when known. Confirm near spellings and ask which item the user meant if several match. Use the selected
  item's stable ID or canonical name in the action tool, as its schema requires.
- An owner can `PUT /api/vocabulary/{source}/{id}/correction` with e.g.
  `{"aliases":["goo foe two"],"pronunciation":"Goofo Two"}`. Corrections are saved beside
  the scene settings in `speech-corrections.json` and apply again when a source republishes
  the same ID. An empty object clears the correction. Kokoro substitutions apply only to the
  spoken copy of the text.
- Register plugin-specific actions on the existing plugin tools. Use `Tool::phrases` or MCP
  tool metadata `"_meta":{"glass/voicePhrases":["mark this game as played"]}` for example
  utterances. Keep the input schema and checks on the actual tool. Widget moves already
  share the core parser for verbs, corners, shelf positions, and center.

When adding an integration whose items people can say or hear, provide a vocabulary
snapshot and use the shared resolver for aliases. Include a regression case for an
ambiguous name before using a resolution to change state.
