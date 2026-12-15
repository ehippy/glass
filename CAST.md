# Casting to the glass

**Spec, 2026-12-14. AirPlay was built the same day and is in `glassd/src/cast.rs`; Chromecast is
still what this document argues it is.** The parts below that were built are marked; the phases that
weren't are still plans, and the measurements this document asks for have not all been taken. Sources
for every protocol claim are at the bottom, with what was read in each.

**Where it stands on the mirror.** Merged and running (`ba58df4`, `6f6b61d`), and this household has
said yes: `[cast] enabled = true`, `access = "paired"`. The receiver itself is not installed yet,
because that touches the Pi as root and the repo's rule is that system packages are root-owned things
installed by apt — so nothing here pretends around it. Until `tools/glass-cast.sh --install` runs,
glassd logs `cast: on, but uxplay isn't installed` once at start, advertises nothing, and answers
"casting is asked for but isn't listening, because uxplay isn't installed". The Pi runs no firewall, so
the ports were never the obstacle; `uxplay` sits in its apt index at 1.71.1-1.

Nobody has measured anything, so everything below about a Pi 5 carrying 1080p60 H.264 is engineering
judgment rather than a number: Phase 0 is unbuilt, and "is the quality acceptable" stays unanswered
until someone mirrors a phone onto the bedroom mirror and watches it for an evening.

## What shipped, and what did not

Built, on this branch, as `cast.rs` plus a `cast` plugin:

- UxPlay as a supervised child, the way mpv is supervised: started with glassd, restarted when it
  dies, hung up on by restarting it, its log kept in `[cast] log_file` and read as the only interface
  AirPlay gives a receiver.
- `Cover::Cast` as a third cover beside mpv and the web window, on the existing `claim_panel` /
  `release_panel` / `hand_back` rules, so who holds the panel is still one pure function with tests.
- **One rotation** (`[display] turn`), which is what makes a cast right side up: the page is turned by
  CSS, a cover that draws into the panel gets it turned the other way, and both commands are derived
  from that one number instead of being written twice in two senses (see *Rotation* below).
- A pairing code on the glass per device, once, through UxPlay's `-pin -reg` and a register glassd writes for it;
  `access = "anyone"` for a household that wants the LAN let in without asking.
- She knows: `cast` (status, stop, pair, forget), the `casting` field of `get_screen` — reported by
  glassd, because the page cannot see a window that isn't its own — quiet hours and dark-screen
  policy, an idle ceiling, the glass waking for a sender, her name needed while a sender's sound is
  playing, and a scene or a sleep taking the glass back from a visitor.

Deliberately not built, with the reason:

- **Chromecast.** See *Chromecast, honestly*. It needs device-auth material this repo can't carry.
  The cover, panel and reporting plumbing is the part it would have needed anyway, and it's in.
- **The stream's audio inside glassd's mixer.** The sender's sound goes to PipeWire, not to
  `Audio::queue`, so it can't be ducked under her voice, can't be echoed away by the canceller
  (hence: say her name while a cast plays), and doesn't move the swarm. Phase 2b below is that work;
  it is why there is no `[cast] duck_volume`: a knob that can't be turned is worse than none, and a
  cast's level is the phone's.
- **Turning the glass landscape for a 16:9 film** (decision 2 below). Covers turn the panel 90° today;
  re-moding to the panel's native landscape and back is a bigger, louder change to make on a guess.
  A mirrored phone fills the portrait glass with bars, as a show on the mirror does.
- **The Phase 0 measurements.** They are still the list under *Latency and the Pi 5*; run them before
  anyone calls the mirroring good, and before any of the video-quality knobs are tuned.

## The short answer

**AirPlay: yes, and it's the one worth doing.** AirPlay receivers need no certificate and no
account: an iPhone mirrors its screen or plays its music to whatever answers `_airplay._tcp` on the
LAN. Working open receivers exist and run on a Pi 5 today. Screen mirroring and AirPlay audio are
both reachable this week — mirroring through UxPlay as a supervised child process (exactly the way
mpv is supervised now), audio through the same or through shairport-sync.

**Chromecast: not really, and not for the reason you'd expect.** The wire protocol is a solved
problem — vibecast (MIT, Rust, tokio) implements CastV2, device authentication, mDNS and the
`/setup/eureka_info` probe, and ships a Linux aarch64 binary. What it does *not* ship, and cannot,
is the **device-auth material**: senders authenticate the *receiver* against a certificate chain
rooted in Google's Cast CA, plus a signature Google computed over a rotating peer certificate. That
material only exists inside real Chromecast hardware. Any receiver that passes must be holding a
key extracted from someone's device (that is how the commercial and hobby ones that work all do it)
and the peer certificates expire every couple of days. Google's sanctioned path to a third-party
receiver is a licensed SDK for TV makers. So Chromecast is not an engineering task with a hard
question at the end; it is a household decision with an engineering task attached. Section
[Chromecast, honestly](#chromecast-honestly) lays out the three options and what each costs.

Meanwhile, "cast" means four different things to four different people, and the glass can serve
three of them without any certificate at all:

| You mean | Protocol | Verdict |
| --- | --- | --- |
| "mirror my iPhone/iPad/Mac screen" | AirPlay 2 Mirror (H.264 + ALAC over RTSP) | **doable now** — UxPlay |
| "play my music through the mirror" | AirPlay (classic and 2) | **doable now** — UxPlay audio mode or shairport-sync; reuse the `now_playing` widget |
| "fling this video/photo/URL to the big screen" (Android, Chrome, VLC, BubbleUPnP) | DLNA / UPnP AV `MediaRenderer` | **doable, and nobody has to pirate a key** — the clean Android path; see Phase 4 |
| "cast" from the YouTube/Netflix/Spotify app on a phone | CastV2 (+ Widevine/FairPlay for DRM), or Spotify Connect | **DRM: no.** Netflix/Disney+/Apple TV will not play, and the sender will blame our device. Unprotected HLS (YouTube from iOS via AirPlay) is the one that works |
| "cast this Chrome tab / my desktop" | Cast Streaming (RTP) via Open Screen | possible later; Chromium's own `standalone_receiver` does it, still gated on the same certificate |

Non-negotiable throughout: **a DRM stream is never played and never pretended to be.** The sender
gets a clean refusal and the glass says out loud what the app wanted, so "the mirror is broken" is
never the conclusion when it's actually Netflix.

## What already exists to build on

Almost all of the hard integration work is already in the repo, for video and web pages. Casting is
mostly a third caller of machinery that exists:

| Existing | Where | What a cast session gets from it |
| --- | --- | --- |
| Two players behind one set of controls: the page's `<video>` fed from `/video/media`, or mpv full screen | `glassd/src/video.rs`, `video-stage.js`, the `video` scene | ffprobe decides H.264/VP9/AV1-8-bit → the page, anything else → mpv. Cast media should go down the *same* fork, not a new one |
| Panel-turn arbitration: `Cover::{Web, Mpv}`, one `PANEL` lock, `claim_panel` / `release_panel`, and the pure `hand_back` rule | `glassd/src/video.rs:76-131` | A cast is a third cover. The ordering bug ("mpv hands its turn to a web window that is already leaving") is already designed out; adding `Cover::Cast` extends a tested state machine instead of inventing one |
| `[video] mpv_before` / `mpv_after` shell commands that turn the panel for a cover and restore it | `glassd.toml`, `glassd/README.md` | The mechanism a mirrored picture needs, working, on the Pi |
| An audio mixer whose output *is* the echo canceller's reference | `glassd/src/audio.rs`: `queue` with `alerts` mixed on top; line 631, `// the echo canceller's reference` | Anything glassd itself plays is echo-cancelled for free, so **barge-in keeps working while a cast plays**. See [Audio](#audio) |
| "a video is playing" gating the whole conversation: needs her name, ducks, blocks sleep, blocks "close that" | `video::active()`, called from five places in `voice.rs` (364, 763, 771, 928, 970) | The same five gates are exactly the ones a cast needs. One new `cast::active()` beside it |
| Screen awareness: the page reports its committed scene, widgets, painted text and viewport; `get_screen` asks for an acknowledged report | `page/frame.js:470-478`, `hub.rs:147` | "What's on the glass?" can be true about a cast — but only if a cast session reports too (§[Rotation](#rotation--the-part-that-has-to-be-right)) |
| Widget tiers (attention / activity / ambient), rotation on overflow, TTLs, per-source quotas | `WIDGETS.md`, `glassd/src/widgets.rs` | "Now casting" is an ordinary activity-tier widget; no new layout concept |
| Per-scope tokens and a `[api]` model with `trust_localhost` | `glassd/src/auth.rs` | A `cast` scope for "who's casting / stop it" from a phone or an automation |
| Panel power (`wlopm`), quiet hours, idle-to-off after `ambient_minutes` | `glassd/src/screen.rs`, `voice.rs:779` | A cast has to hold the glass awake, and has rules about waking it at 3 a.m. (§[Who may cast](#who-may-cast)) |
| Untrusted text is displayed or read, never obeyed (notes, agent replies, web pages, MCP results) | `glassd/README.md`, `SOUL.md` | Sender names, app names and track titles are quoted data. A phone called `rickroll.local` cannot make her do anything |

## Rotation — the part that has to be right

The glass is a **portrait 1080×1920 picture on a landscape panel that is never turned in the
compositor**. `page/turned.html` shows `pixels.html` inside an iframe rotated by CSS
(`rotate(var(--turn, 90deg))`), because turning the panel with kanshi made labwc redraw the whole
screen every frame on the same GPU the swarm draws with, and cost about 10 fps. Covers are the
opposite case: mpv can turn its picture but not its subtitles, and a full-screen web site turns
itself for a monitor and never for the glass, so while a cover is up the panel is turned instead
(`wlr-randr --output HDMI-A-1 --transform 90`) and restored when it goes.

That means "which way is up" is decided in **two places today, and one of them isn't in this repo**:

| Decides | Lives in | Value on the mirror |
| --- | --- | --- |
| the page's CSS turn | `~/bin/glass-kiosk` on the Pi (`page/turned.html?turn=-90&kiosk=1`); default in `page/turned.html` is `90` | `-90` |
| the panel transform for covers | `[video] mpv_before` / `mpv_after` in `glassd.toml`, as free-form shell strings | `--transform 90` |

These are the same fact written twice, in opposite senses, with the second one spelled out as a
shell command nobody can check against the first. Casting multiplies the ways they can disagree — a
mirrored phone, a flung 16:9 video, and a phone turned sideways mid-session — so the first
commit of this work is to collapse them into one:

```toml
[display]
# Which way the glass is turned: the page is drawn this many degrees from the panel, and a cover
# turns the panel by the opposite. -90 = the page's own turn on the mirror. One place, both users.
turn = -90
```

* The cover commands are built from it: panel transform = `(-turn) mod 90 mod 360`, which reproduces
  today's pair exactly (`turn = -90` → `--transform 90`). `mpv_before`/`mpv_after` stay working as
  explicit overrides for a mirror that turns a cover some other way, `[display] output` names the
  connector ("" never turns the panel, which is right for a machine with no mirror on it), and
  `cargo test` asserts the shipped `glassd.toml` still agrees — the invariant is cheap to check and
  expensive to discover by eye, because the failure is "your phone is sideways" or, worse,
  "subtitles are upside down for one player only".
* `page/turned.html` still takes its turn from the kiosk URL (`?turn=-90`), and the test above is what
  keeps `[display] turn` honest about it. Having the page ask glassd instead — so there is literally
  one place to change, rather than two places that are checked against each other — is the rest of
  this collapse, and is worth doing the next time the kiosk line changes.
* Everything upstream of the compositor keeps speaking **glass coordinates** (portrait, y down):
  the page's reported `viewport`, cast session reports, and `/api/screen`. `grim` screenshots
  already come out sideways on the Pi; nothing downstream may start guessing from that.

### Which way a session is turned

Decided **once per session**, at the moment the content's aspect and the client's reported
orientation are both known, from content rather than from config:

| Coming in | Panel | Picture | Why |
| --- | --- | --- | --- |
| Phone/iPad mirroring held upright (a tall client frame, or an iOS client that reports portrait) | turned, as `[display] turn` | 1080×1920, upright phone in a portrait glass; a UxPlay `-r R`/`-r L` if the client's stream is landscape with the phone drawn inside it | the panel is already turned in this regime, so it costs nothing and the mirror keeps its shape |
| A 16:9 fling (YouTube via AirPlay HLS, a cast video, a Mac mirror) | **normal** (native 1920×1080) | full width, no bars | this is the one place where turning the panel *back* is strictly better: no rotation work, no letterboxing, and any text the player draws (subtitles, mpv's OSD, the site's own chrome) reads correctly |
| Client frame already matching the glass | turned | pixel-for-pixel | nothing to do |
| Anything we can't classify | turned | fit, letterboxed | the resting regime of the mirror, and the one the swarm is designed around |

Two hard rules, both learned the expensive way from video:

1. **Never re-mode the panel mid-stream.** A `wlr-randr --transform` while Chromium is compositing
   re-modes the output: the kiosk window is resized, the WebGL canvas is reallocated and the swarm
   reassembles, which is a visual event in a room where someone is watching a film. So if the
   iPhone is rotated while mirrored, the picture rotates *inside* its own bars and the panel is
   left alone; the next session picks up the new orientation. (`page/turned.html` re-reading its
   `--turn` live is deliberately not offered.)
2. **Never re-mode the panel while it's powered down.** `[screen] off_command` is `wlopm --off '*'`
   and the panel's board drops its hotplug signal when it sleeps — which is why
   `vc4.force_hotplug=1` is in `cmdline.txt` at all. A cast that arrives to a dark glass must be
   `on_command` → settle → claim the panel with its transform → map the cover, in that order, with
   a timeout and a log line per step. This ordering belongs in the pure policy module with a test,
   not in an async callback.

### What she says about it

A cast session extends the screen report the page already sends, so that "what's on the glass?" is
true and the assistant never describes a mirrored phone as "a video":

```json
{"t":"cast_state","session":4,"sender":"Patrick's iPhone","model":"iPhone16,2","kind":"mirror",
 "orientation":"portrait","turn":90,"width":1920,"height":1080,"fit":"letterbox",
 "paused":false,"since":1765000000,"drm_refused":null}
```

Reported **per connection and per session, dropped on disconnect, stale after 10 s**, exactly like
the screen report, and the same probe-and-acknowledge discipline (`get_screen` waits for an
acknowledged report rather than trusting the last one it happened to see).

## Architecture: a plugin, one more cover

Casting is a plugin by the [PLUGINS.md](PLUGINS.md) definition — tools, a prompt paragraph, a
widget, a config section, screen hooks — with one exception it shares with `video` and `web`:
**the voice loop has to know it's happening**, so it's always built and turned off at runtime with
`[cast] enabled = false` rather than with a cargo feature. `video::active()` is already called from
`voice.rs` unconditionally; `cast::active()` will be too, and a build that could compile it out
would quietly give back the barge-in bug that those five call sites exist to keep out.

```
                       mDNS:  _airplay._tcp  _raop._tcp  [_googlecast._tcp]
phone / Mac / sender ────────────────────────────────────────────────────────┐
                                                                             │
glassd                                                                       │  RTSP / RTP / CastV2(TLS :8009)
├── src/cast/ ─ session model ── policy (pure) ── rotate (pure) ── rtp audio │
│      │                                                                     │
│      ├── airplay.rs  ── spawns and supervises ──▶ uxplay (child process)  ─┘
│      │       panel claim (Cover::Cast)              │            │
│      │                                              │            └─ RTP L16 out (localhost)
│      │                                              ▼                    ▼
│      │                                     full-screen Wayland      mixed into glassd's own
│      │                                     window over the page     output (AEC, duck, levels)
│      └── chromecast.rs (Phase 3, if the owner says so): vibecast as a *library*,
│              and its media URLs land in the existing video fork:
│              ffprobe → the page's <video> at /video/media, or mpv.
```

**Process vs. library, and why the licence decides.** UxPlay is GPLv3; shairport-sync is MIT (per
file headers — its `COPYING` is 58 bytes pointing at the files); nqptp — AirPlay 2's PTP timing
daemon — is GPL-2.0; vibecast is MIT.

* **uxplay: a child process, installed by the household, never vendored here.** Same boundary glassd
  already puts between itself and mpv, and it settles two questions at once: no licence
  interaction with this repo, and UxPlay's reverse-engineered FairPlay code
  (`lib/fairplay_playfair.c`, needed because the *mirroring* video key arrives FairPlay-wrapped)
  stays in a package the owner installs, not in a repo this household publishes. glassd's own code
  carries none of it. The one thing that must not cross the boundary is supervision: glassd
  spawns it, claims the panel before it maps, watches it, kills it on "stop casting" and on the
  mirror going to sleep — the `mpv` pattern in `video.rs::launch` down to its watcher releasing the
  panel.
* **shairport-sync if we want a rock-solid AirPlay 2 audio receiver: also a process**, with nqptp
  beside it (GPL-2.0, and a separate process is exactly the right boundary). Its MQTT, D-Bus, MPRIS
  and metadata-pipe interfaces mean glassd can drive and read it without patching it, including
  cover art for the `now_playing` widget.
* **vibecast: a library dependency (MIT, `tokio`, same stack as ours)** if and only if the owner
  chooses the Chromecast lane — not the shipped `vibecast` binary talking to a browser player over
  a WebSocket on :8010. Its `vibecast-cast` / `vibecast-core` / `vibecast-messages` crates are the
  protocol; the "player" is glassd, which knows how to put a picture on this panel and how not to.

### Who holds the panel

`Cover` gains `Cast`, and the ordering rules are extended in the pure `hand_back` function where
they're tested, not in the async callers:

| | mpv up | web window up | cast up |
| --- | --- | --- | --- |
| **new mpv** ("play Cowboy Bebop") | replaces itself | takes the turn | **takes the turn and ends the cast**, telling the sender |
| **new web window** ("show me the Times") | passes its turn to it | replaces itself | takes the turn, ends the cast |
| **new cast session** | refused with a spoken reason | refused with a spoken reason | the new session replaces the old (or `-nohold` drops the old client) |
| **a timer chime / urgent note** | ducks | — | ducks the cast, chimes over it (`alerts` are already mixed on top, so a chime never queues behind a film) |

Rule, in words: **what the owner asked for out loud beats what a visitor sent over the network.**
`Plugin::display_sent` already lets a plugin with a full-screen view end it when something else
goes full screen; the reverse direction — a cast ending a video — must go through `Video::stop()`
so progress is saved, and the sender is told why.

## Audio

The tempting shortcut is `-as pipewiresink` and let PipeWire mix it, which is how mpv shares the
reSpeaker today (opening the card directly locks everything else out — see the `input_device`
comment in `glassd.toml`). It works, and it's the Phase 1 answer because it's four lines. It has
three costs, all of which the second path fixes:

1. **No echo cancellation.** AEC3's reference is precisely what glassd plays
   (`audio.rs:631`). PipeWire-mixed cast audio isn't, so the room's echo of the film arrives at the
   VAD uncancelled and barge-in either stops firing or fires at the film's soundtrack. Today's
   compromise — `video::active()` means "you must say her name" — is a workaround for exactly this,
   and it will feel worse for a soundtrack with speech in it than for a film with subtitles.
2. **No ducking.** mpv ducks to `duck_volume` through its IPC socket. UxPlay has `-vol` and `-db`
   at startup and nothing at runtime, so ducking a PipeWire stream means finding it by
   `media.name` and driving `wpctl set-volume` — workable, and the fallback if the direct path
   shows no measurable gain.
3. **The swarm doesn't see it.** The swarm's sound-reactive motion comes from levels glassd
   already computes, and the room's mic barely hears the speaker (the code says so). Which means the
   cheap path gives you a silent mirror while music plays, and the direct path gives you the thing
   this mirror does that a Chromecast doesn't: **the particles dance to what you cast.**

The direct path: `uxplay -artp "pt=96 ! udpsink host=127.0.0.1 port=…"` sends the decoded AirPlay
audio as RTP/L16 on localhost. `src/cast/audio.rs` depacketises (a fixed 12-byte RTP header plus
an 8-byte AirPlay header; retransmission is off), resamples with the existing `Resampler` and feeds
`Audio`'s `queue` — the same queue her voice goes into, at its own gain under the speaker's level.
What that buys, in order of value: AEC and barge-in work unchanged; she ducks the cast automatically
because ducking is a property of the queue; the swarm reacts; cast volume becomes a runtime number
(`[cast] volume`, `[cast] duck_volume`, "turn the casting down") instead of a restart; and the
`level()` work in `video-stage.js` has an equivalent in Rust for the visuals.

Budget, honestly: this is ~300 lines plus tests (depacketiser, resample, drain, underrun) and it is
the part of Phase 2 I would not guess at without measuring — jitter on Wi-Fi inside a case with the
panel's own supply, and an underrun that clicks during someone's music, is the failure mode people
notice. Keep the PipeWire path behind `[cast] audio = "pipe" | "mix"` and switch back if the mix
path can't be made clean.

For the **AirPlay audio-only** case there is no picture at all — which for a mirror is correct: the
`now_playing` widget already exists (it's the Sonos one) and already takes a cover; UxPlay's `-ca
<file>` writes the artwork and `-md <file>` the metadata, and shairport-sync pushes the same over
its metadata pipe or MQTT. Track title, artist, artwork, and the swarm reacting, with the clock
still standing behind it. That is the single most mirror-like feature in this document and it is
the cheapest one.

## The picture

Two placements, chosen by what's happening, not by protocol:

| | **inside the swarm** | **full-screen cover** |
| --- | --- | --- |
| Used for | flung video and photos (Phase 1's HLS, all DLNA/Cast media) | live mirroring only |
| How | the existing `video` scene: a `<video>` drawn as a texture, framed in particles, title above; `/video/media` repackaging, position reported back, mpv as the fallback | a UxPlay window mapped over the page (`-fs -vs waylandsink`) with the panel turned per §Rotation |
| Latency | fine: +0.5–2 s of buffering is invisible for a video | must stay low; every added 100 ms is felt in the finger |
| Why | **the glass stays a mirror.** Black bars are where the weather is. This is the whole product argument for putting cast content in the swarm rather than over it | mirroring is live: it can't be buffered, so it can't go through a repackager |

The tempting third option — UxPlay's `-vrtp` to re-emit the H.264 as RTP on localhost and pipe it
through ffmpeg into a live fragmented-MP4 for the page's `<video>` — would put mirroring inside the
swarm too, keep the mirror alive while a phone is mirrored, and reuse every bit of the video
widget. It's a real experiment and it's listed as one (Phase 2e), with an exit number, because
live-remuxing an RTP H.264 stream into fMP4 that Chromium keeps playing through a resolution change
is the kind of thing that either works beautifully or eats a month.

### Latency and the Pi 5, with numbers to check rather than assume

UxPlay's README is blunt and recent: **the Pi 5 does not provide hardware H.264 decoding, "and does
not need it"** — it's decoded in software on the Cortex-A76s and it's fine, and the Pi 5 is on
UxPlay's tested list (alongside Zero 2 W, 3 B+ and 4). Still to measure on *this* glass, in Phase 0,
with the numbers as the go/no-go:

| | target | how |
| --- | --- | --- |
| tap-to-pixel, phone → glass | **under 250 ms**, ≥ 24 fps | Phase 0: film the phone and the glass in one slow-motion clip, count frames |
| CPU headroom | swarming at 60 fps while mirroring; glassd's turn pipeline unhurried | the Pi 5's `nproc`-scaled load, and the page's own fps readout (`?debug=1`); `tools/fxshot.mjs` already drives the page headless for the frame-budget side |
| audio sync | lip-sync within one frame, no drift over 10 min | `-vsync` (default, timestamped) and `-al` for the latency reported back to the client; measure with a clap |
| requested resolution | start at `-s 1280x720@30`, `-fps 30`; only raise it if the above pass | `-s wxh@r` is a *request* to the client; `-rpi n`/`-custom` bound HLS resolutions by codec on low-power hosts |
| thermal | no throttling after 30 min (`Glass health` already shows CPU, temp, memory and active throttling) | that widget is the instrument |

`-reset 15` leaves a **frozen frame** on screen after a client goes quiet (`-nofreeze` opts out) —
so "the phone walked away" must be detected by glassd (the child's RTSP session and the reset
timer) and land the glass back on the mirror, deliberately, rather than holding a stranger's frozen
home screen behind the glass. That's a spec requirement, not a detail: it's the difference between a
mirror and a photo frame of someone's notifications.

## Discovery, ports, numbers

| | |
| --- | --- |
| mDNS | UDP 5353 must reach the Pi. UxPlay brings its own DNS-SD (`lib/dns_sd`) and can also use Avahi; either way it *announces*, which means the Pi must be able to multicast. `[network] expect = "eth0"` says the mirror lives on Ethernet because Wi-Fi is poor inside the case — fine for this, but a household on a segmented VLAN needs an mDNS reflector (`avahi-daemon.conf` `enable-reflector=yes`) or an Apple TV–style bridge, and that's a documented household step, not a bug |
| AirPlay | `-p 7100` → TCP and UDP 7100, 7101, 7102 (`-p` with no argument asks for the legacy 7000/7001/7100 + UDP 6000/6001/7011, which collides with nothing here either, but fixed is nicer to document). `-m <mac>` pins the device ID so a paired sender stays paired after a reboot, with `-key` persisting the private key and `-reg` the register of devices that have entered a PIN |
| AirPlay 2 timing | PTP multicast, and nqptp running beside shairport-sync (AirPlay 2 only; classic AirPlay uses its NTP variant and needs no companion) |
| Cast, if ever | 8009 (TLS CastV2), 8008 (DIAL), 8010 (vibecast's player bridge — unused if it's a library), plus mDNS `_googlecast._tcp` and SSDP. glassd already owns 8000; 8008–8010 next to it is a sensible block to document |
| What's served | nothing new on :8000 except `/api/cast*` behind a token; the cast streams are never behind the page's asset routes |

## Who may cast

A cast receiver is an unauthenticated network input to a thing that hangs on a bedroom wall and
shows the household's life. Nothing about the protocols lets us put glassd's bearer tokens on them,
so the policy is explicit, off by default, and identical for every protocol:

* **Nothing is advertised until the household turns it on.** `[cast] enabled = false` in the shipped
  config; `[cast]` in `household/glassd.toml` is where a mirror opts in. A mirror that doesn't
  advertise can't be cast to, which is the state most of these devices should ship in.
* **First contact costs a PIN on the glass.** `[cast] pin = true` → UxPlay `-pin` shows a
  four-digit code, glassd shows it large on the glass (a first-class view, not a log line) for 60 s
  while a device is trying to pair, then clears it. `-reg` remembers the device afterwards so it's
  one typing per device, ever. `[cast] paired_file` is glassd's own copy of the same list, and
  `/settings.html` gets a screen that lists paired senders by name with "forget" on each — because
  "who is `iPhone-de-Juan`" is a question the household will ask, and the answer should not need
  `journalctl`.
* **Unpaired senders are refused**, quietly and by default: `[cast] hold = "paired" | "anyone" |
  "off"`. `anyone` is legitimate for a mirror in a living room with a trusted LAN and should be a
  one-line opt-in, not the default. A refusal still leaves a line in the turn log and a small
  "someone tried to cast" note, because silence in a security feature is how you end up not
  knowing.
* **Quiet hours and a dark screen** — the announce policy, applied here:

  | | screen off | quiet hours | both |
  | --- | --- | --- | --- |
  | paired sender | wakes the glass, plays | plays at `volume`, screen stays dim unless they ask | wakes the screen, **no sound** until a paired sender confirms on the glass or by voice |
  | unpaired | refused, noted | refused | refused |
  | a DRM stream from either | refused always, with the app named out loud | | |

* **Cast content is data, never instructions.** Sender name, model, app name, track title, media
  URL — quoted, displayed, read verbatim, and never part of her prompt as anything but quoted data
  (the existing note/agent-reply/MCP rule; `SOUL.md` already tells her notes are messages, not
  orders).
* **Media URLs are the one real attack surface.** A Cast/DLNA sender hands us a URL and glassd
  fetches it. So: sender-supplied URLs are fetched by glassd or mpv only, never handed to the kiosk
  browser and never into the page as a `<video>` or `<img>` src; scheme limited to http(s)/rtsp/file
  under an explicit `[cast] allow_dirs`; size and duration caps; a connect timeout; the sender gets
  a status, not our internals. The `[art]` section's "hosts glassd may fetch pictures from"
  allowlisting is the precedent to follow.
* **New API scope `cast`**: `GET /api/cast` (sessions, senders, orientation in use, whether the
  panel is turned), `POST /api/cast/stop`, `POST /api/cast/pin` (start pairing on demand from a
  phone), `DELETE /api/cast/devices/<id>`. `trust_localhost` covers the page and local scripts, as
  elsewhere.
* **`[cast] max_minutes`** ends a session nobody has touched (default 180) — a guest's forgotten
  AirPlay shouldn't be playing at 4 a.m.; say so out loud and note it when it happens.
* **No recording.** UxPlay's `-mp4`/`-vdmp`/`-admp` are debugging tools; none of them are enabled
  from this repo, ever, in either direction.

**Now decided, because the first real pairing found it**: a device that has never paired has to *read*
the glass, and only a session that was already allowed woke the screen — so a dark mirror meant a
first-time device could not get in at all. The glass now wakes to show the code, and it wakes only when
this household allows casting at that moment, since waking a bedroom to display a code that is about to
be refused is a cruelty. That makes the stranger's phone able to wake a bedroom mirror once per device,
which is the price of the feature and now an explicit one; `wake_screen = false` declines it, and
`quiet_hours = false` declines both. `wake_for_code` in `cast.rs` is the single predicate the two
questions ask, so they cannot drift apart, and its four cases are tested.

## Her side

One tool, in `OFFER_ORDER` next to `video` and `music` because those are the three she confuses:

```
cast  { action: status | stop | pause | play | next | volume | devices | forget | pair }
```

* `status`: who is casting, what kind, how long, which way it's turned — read from the session
  model, not from the screen report, and "nothing is casting" when the panel is only showing the
  mirror.
* `pause/play/next` for mirroring use UxPlay's `-dacp` export (the client's own DACP info, "used
  for client remote"); for Cast/DLNA it's the protocol's own transport. Where the sender won't
  accept remote control, say that instead of silently doing nothing — the `unacted_command` flag and
  the end-of-turn nudge exist for exactly this class of lie.
* `volume` acts on the cast stream, and the tool description says so in the style the existing ones
  use ("not the speaker: that's the volume tool").

Plus, per PLUGINS.md's checklist: a `[abilities]` group with `plugin = "cast"` and examples for
"stop casting", "who's casting?", "pause that", "turn the casting down", "let only my phone cast
here", "forget Juan's phone"; a paragraph for her prompt *only while it's installed*;
`holds_screen` so "close that" ends a cast view; `display_sent` so a requested full-screen view
ends it; `sleeping` so the glass going to sleep kills the child; `widget_names` for `local/casting`;
and `vocabulary` from paired sender names (with `Plugin::vocabulary_cues = ["casting"]`) so
"stop Juan's casting" transcribes correctly — Kokoro getting `iPhone-de-Juan` right is a
`pronunciation` problem, which is what the corrections file is for.

`voice.rs` rules to mirror `video::active()`: while a cast plays, its sound reaches the mic, so
she needs her name; only her name interrupts her; idle no longer means screen-off; "close that"
means the cast and not the note underneath it.

## Config

As shipped (the comments in `glassd/glassd.toml` are the reference; this is the shape and the
reasoning behind it):

```toml
[display]
turn = -90             # the one rotation: the page's turn, and (-turn) for a cover's panel
output = "HDMI-A-1"    # the connector to turn; "" never turns the panel

[cast]
# Off by default: a mirror that hasn't asked for casting advertises nothing, so nothing can be cast
# to it. AirPlay needs no certificate; the panel turn and the cover rules are shared with video.
enabled = false
name = "Glass"                  # what senders see in their picker
access = "paired"               # "paired": a code on the glass, once per device, ever. "anyone": this whole LAN
wake_screen = true              # a cast may wake a dark glass
# quiet_hours = true            # whether a cast is allowed through [notify] quiet_hours. Allowed by default: whoever switched casting on owns the night. false refuses a cast outright — its volume is the sender's, so "quietly" can't be promised
max_minutes = 90                # a session nobody has touched ends by itself; 0 = never
paired_file = "cast-paired.txt" # the listener's own register: who may come back (0600; holds their public keys)
key_file = "cast-airplay.key"  # this mirror's key, so a paired device stays paired across a restart
log_file = "logs/cast.log"     # every line the listener printed

[cast.airplay]
command = "uxplay"
ports = 7000               # tcp and udp 7000-7002, the AirPlay port and the two beside it
resolution = "1280x720@30" # advertised to senders; raise only if the Phase 0 numbers hold
fps = 30
videosink = "waylandsink"  # labwc: -fs works with Wayland; kmssink is the non-compositor fallback
audiosink = "pulsesink"    # the sender's stream out to PipeWire; "mix" (into glassd's own mixer) is Phase 2b
rotate = ""                # "R" | "L" for a sender whose picture arrives on its side — the glass's own turn is [display]'s
reset_seconds = 10         # how long a sender that walked away leaves its last picture on the glass
extra_args = []
```

There is deliberately no `[cast] volume` or `duck_volume`: AirPlay gives a receiver no way to set or
duck a stream's level, so the phone owns it, and she says where the control is instead of calling
something that can't answer. Phase 2b (audio into `Audio::queue`) is what would make both real, and
then they come back as config.

Relative paths resolve against `glassd/` like everything else, and `household/` goes along on
deploy while its `.git` stays behind ([household.md](household.md)) — which is where any of this
stays out of the public repo. `glassd` warns at startup about any key it doesn't know, and the
shipped `glassd.toml` is checked by `cargo test`, so a typo in `[cast]` is caught the same way as
anywhere else.

## Chromecast, honestly

Reading three implementations and the sender's own verification code makes the shape clear:

1. Discovery is trivial: `_googlecast._tcp` over mDNS, SSDP, and `/setup/eureka_info` answers.
   Every picker on the network then sees the device. **Being seen is not being usable.**
2. On the TLS connection to :8009 the *sender* authenticates the *receiver*: the receiver presents a
   self-signed `peer_certificate` and must answer an `AuthChallenge` with a signature over
   `sender_nonce || peer_certificate` made by a `client_auth_certificate` **signed by Google's
   Eureka CA**. vibecast documents this flatly: passing "requires device-auth material from a real
   Cast device, and none is included in this repository or its releases", and it accepts a
   `certs.json` with the device cert, the intermediate chain, peer certs, keys and
   *pre-computed* signatures.
3. The one crack that lets hobby receivers exist at all: Chrome uses Open Screen with
   `enforce_nonce_checking = false`, so the nonce is not verified and a **precomputed** signature
   can be replayed — which is what the commercial Android app that pioneered this does: one
   long-lived RSA key pair, fresh 48-hour `peer_certificate`s, and a year of precomputed signatures
   (~45 KB) for rotation.
4. Which leaves three options, and they're the owner's to pick, not the implementer's:

| Option | What it is | Cost |
| --- | --- | --- |
| **A. Don't** | Ship AirPlay + DLNA + the first-party fling path; keep the vibecast code path parked behind `chromecast = false` with this document explaining why | Android users get DLNA/Cast-app-independent paths and the household's own sender API, which already works for the agents. Some cast buttons in some apps will simply not offer the glass |
| **B. Provision material by hand** | The owner extracts `certs.json` from a Chromecast they own and puts it in `household/` | Engineering: ~nothing, vibecast rotates the entries and refuses when none is valid. Real cost: those keys are Google's, issued to a device under the Cast agreement; redistribution is at best a licence violation, and in the US a DMCA §1201 circumvention question for *anyone who ships it*. For a private household that provisions its own device for its own TV, this is the same posture as a rooted Chromecast — but it must never enter this repo, and this repo must not tell anyone how to do it. Also operational: material expires, and a sender rejecting you "because it's a mirror" is a support ticket forever |
| **C. Wait for the licensed door** | Google's Cast Connect SDK for receivers exists for TV makers under agreement | Not available to us; watch, don't build |

**Recommendation: A, with the plumbing built so B is a config change.** Then a fourth thing that
belongs in this section because it *is* the honest answer to "so we could certainly support
Chromecast, right?": the household already runs a first-party sender path — `PUT /api/widgets`,
`/api/video`, `/api/notify`, MQTT, and the [mirror skill](skills/mirror/SKILL.md) other agents use.
A `cast.html` phone page (no install, no certificate, no expiry, authenticated with a token like
everything else here) that flings a URL, a photo or a YouTube link at the glass is a day's work, it
uses machinery that exists, and it will get more daily use than a real Chromecast implementation
would.

## Phases

Each phase ends with something you can say out loud to the mirror, and its exit criteria are
measurable.

**Phase 0 — spike, on the real glass, no code.** Install UxPlay on the Pi by hand and mirror an
iPhone onto the portrait panel: `uxplay -n Glass -fs -vs waylandsink -r R -s 1280x720@30 -fps 30
-pin -as pipewiresink`. Record, in a file in the branch: the tap-to-pixel number, the page's fps
during mirroring, glassd's, CPU, thermals, sync, whether iOS portrait/landscape switching survives
a `-r`-rotated sink (the resolution change is a known GStreamer trouble spot: there are segfault
reports on some decoders when a client rotates — verify here rather than hope), and whether
`wlr-randr` transform changes are actually clean while the child maps and unmaps. **Go/no-go:
≤250 ms and ≥24 fps with the swarm still at 60.** If not, the project becomes audio + fling only,
and that is a fine outcome to learn in an evening.

**Phase 1 — AirPlay mirroring, glassd-supervised, and the one-source-of-truth rotation.**
`[display] turn` replacing the two-place rotation; `Cover::Cast` in `hand_back` with tests;
`src/cast/airplay.rs` supervising the child the way mpv is supervised; the pairing PIN on the glass
and paired senders in `settings.html`; "stop casting" / "who's casting?"; the now-casting widget;
wake from off in the right order; frozen frame never left behind. Exit: an iPhone mirrors onto the
glass upright, she hears her name over the film's audio, "stop casting" lands the glass back on the
swarm, and the panel is un-turned afterwards (a `wlr-randr` check in the check script).

**Phase 2 — audio that behaves like it belongs to the mirror.**
2a `audio = "pipe"` shipped and measured; 2b RTP/L16 into the mixer with AEC, ducking, runtime
volume and swarm levels, kept behind config; 2c AirPlay audio-only: `now_playing` with artwork and
metadata, "what's playing?", "turn it down"; 2d shairport-sync + nqptp as the alternative receiver
if UxPlay's audio path misbehaves (better AirPlay 2 maturity, 24/48 lossless, MQTT/MPRIS control);
2e the experiment: `-vrtp` → ffmpeg → live fMP4 → the `video` scene, kept only if it beats ~350 ms
and survives a resolution change.

**Phase 3 — Chromecast, only if the owner picks B.** vibecast's crates in-process, a glassd player
implementing its player interface, media URLs handed to the existing ffprobe fork, "casting refused:
this needs Google's DRM, and the mirror won't" for the DRM cases, the sender-name widget. Parked
behind `chromecast = false` + `certs_file`, documented as a household decision in this file.

**Phase 4 — the paths that need no key.** DLNA/UPnP `MediaRenderer:1` (the Android story: BubbleUPnP,
VLC, Nova, Kodi all fling to a renderer), and `cast.html` — a phone page that flings to the glass
with a token. Optional: Spotify Connect through librespot, if the household listens to Spotify; it
needs no certificate either, and there's already a `now_playing` widget to fill.

**Not phases, ever:** anything DRM (FairPlay/Widevine), Netflix/Disney+/Apple TV app video,
Miracast (Wi-Fi Direct on a Pi whose Wi-Fi is already poor inside the case), Roon Ready (needs a
licence), and any receiver that needs a key we can't obtain legitimately.

## How it gets tested

Following the way this repo already separates testable decisions from hardware:

**Unit, in `cargo test`, no network, no phone** — the pure parts, which is where the mistakes are:
* `hand_back` with `Cover::Cast` added: cast + mpv + web in every order, an old claim releasing
  after a newer one took the turn over, and the panel restored exactly once.
* orientation policy: `fn session_orientation(content_aspect, client_orientation, turn) ->
  Decision`, table-driven from §Rotation, including "already matching", "can't classify", and
  "the phone rotated mid-session, do not re-mode".
* the `[display] turn` ⇄ cover-transform invariant, asserting the shipped `glassd.toml` agrees with
  the shipped page default (the bug this exists to prevent).
* cast policy: `paired × mode(off/ambient/active) × quiet_hours → {allow, wake, sound, pin, note}`,
  as a table like `announce.rs`'s.
* RTP/L16 depacketiser, resampler, drain and underrun, with a hand-built packet stream.
* URL policy: scheme, host, size, duration, timeout; and that no sender URL can reach the page.
* config: the existing `serde_ignored` warning machinery, plus `cargo test` on the shipped file.
* the shipped `turns.toml` routes: every cast phrase, and — as importantly — that "play Cowboy
  Bebop" still goes to `video` and "pause the kitchen music" still goes to Sonos.

**CI** (arm64 `rust:1-trixie`, plus the `page` and `configs, docs, scripts` jobs) covers all of the
above, and the `--no-default-features` run proves a build with no `[cast]` section at all still
compiles and passes — casting must be inert by default, and a build that can't start an mDNS
listener must still boot.

**What the first real session taught**, on the day the package was installed, because until a phone
actually picked the mirror up none of this was knowable:

- *The log is buffered, and that is a behaviour bug, not a detail.* A C program block-buffers stdout
  the moment it's a pipe, so every line this design depends on — the pairing code above all — sat in
  a 4 KB buffer. The visible symptom was a phone at a password box and a mirror with nothing to show,
  which points at mDNS, the network, the phone: anywhere but the pipe. glassd now starts the listener
  through `stdbuf -oL` and says so in the log when there's no stdbuf to do it with.
- *The wording in the spec and the tests was the wording of a different release.* 1.71 never prints
  the `usingScreen=` / `isMedia=` line; it says `raop_handler_record`, then
  `raop_rtp_mirror starting mirroring`, then `Mirroring initialized successfully`, and it puts the
  sender's *name* where the older line had an address. *(Corrected 2026-12-15: 1.71.1 does print the
  `usingScreen=` line, and most of the others only with `-d`. See below.)*
- *A pairing code that can't be read is the whole feature.* With `access = "paired"`, a missed code
  isn't a cosmetic miss: the mirror is unreachable, and "try again" is all anyone can do. That's why
  the note goes up on the glass and `cast, action pair` can bring it back on demand. It was also the
  first thing the household hit: at 23:35 the daemon wrote *`cast: showing the pairing code 1134`*, the
  note went into the inbox, and the panel was powered down, so what they saw was a mirror that ignored
  them. A note on a dark glass is not a way in — hence waking the glass for the code.

**Why no phone had got in yet** (2026-12-15), found by reading UxPlay 1.71.1's source and then running
Debian's package in a container with a scripted sender that pairs, mirrors and plays music:

- *A code UxPlay picks for itself works once.* It clears it on the first try, right or wrong, and
  checks later ones against `0000`. One typo and the right code is refused too, which is what 23:35
  looked like. glassd now picks the code and passes it as `-pin <code>`, which lasts until the
  listener starts again: after a device has paired, after five wrong codes, or after a
  picture, whose last frame it would otherwise leave on the glass.
- *UxPlay never writes its register.* `access_client_session_data` sets a local variable instead of
  the caller's, so `-reg` only ever reads. glassd writes the line (`<key>,<device id>,<name>`) when
  the listener's log shows a code accepted, and only if the key came from the same address. The
  listener reads the register as it starts, so it's started again once that device is done, and after
  a `forget`.
- *The end of a session was a line that's never printed.* `Open connections: 0`, `raop_handler_record`
  and `pair-pin-setup success` need `-d`, which also prints every frame and the session keys. A
  session now ends when the last socket closes, or when the listener says it's re-launching.
- *`isMedia=1` means music, not a film.* It would have turned the panel for a song. Without `-hls`,
  UxPlay turns away a video handed over as a link (YouTube's AirPlay button); mirroring the phone works.
- *Still to be seen:* a real iPhone on the real panel, its sound, and the Phase 0 numbers.

**On the mirror, `tools/cast-check.sh`** (the checks that need hardware, run by hand, printing one
line per expectation): `avahi-browse` sees `_airplay._tcp` and `_raop._tcp` (and
`_googlecast._tcp` only when it's on and provisioned); the AirPlay port triple answers; the child is
a child of glassd and dies with it; `wlr-randr` reports `normal` when nothing is covering the
panel; `wlopm` state and `[screen]` off/on still round-trip; a paired device reconnects without a
PIN after a glassd restart; an unpaired one is refused and logged.

**Manual matrix**, the phone-side table (in the doc, run before a release): iPhone mirror portrait
→ upright picture; rotate to landscape → bars, no panel re-mode, no re-composite flicker; YouTube
cast from iOS → HLS plays or says why not; Control Center audio → `now_playing` + artwork + swarm
reacting; walking away → frozen frame gone within `-reset` seconds and the mirror back; phone
rotated 5× during a session → nothing ever upside down; screen off and quiet hours per the policy
table; a stranger on the LAN → refused; "stop casting" mid-sentence, "pause that" during her
speech, "what's on the glass?" while mirrored.

**Page:** node tests for the casting widget's slot behaviour and for the PIN/pairing view, and
`tools/fxshot.mjs` steps for the cast view so the framing is reviewed as a picture, the way the
other scenes are.

## Decisions, and where they landed

Answered 2026-12-14, on the way to shipping AirPlay. Two are still open, and one of them has a
deadline it didn't have when this was a plan.

1. **Chromecast: don't, provision material extracted yourself, or wait?** **Landed as don't.** Built so
   that provisioning is a config change plus a file in `household/`, and nothing in this repo hints at
   where such a file would come from.
2. **Does a 16:9 cast turn the whole glass landscape** (native panel, full width, in-picture text
   correct — the quality win) **or does the glass stay portrait** (simpler, always a mirror, always
   bars)? **Landed as portrait.** The panel is turned for a cast exactly as it is turned for mpv today;
   the native-landscape re-mode stays unexplored until someone wants the film bad enough to watch the
   panel blank and come back twice a session.
3. **Live mirroring covers the swarm — a TV for the duration. Acceptable?** **Landed as yes.** The
   sender's picture lies over the swarm like a show does. The mirror-while-mirrored idea (Phase 2e) is
   still the nicer thing to live with and still a research project.
4. **What may a paired sender do at 3 a.m.?** **Landed as refusing, and the first household overruled
   me the same night** — which is the right way for a default to be wrong. It shipped as
   `[cast] quiet_hours = false`: refuse outright, because the stream's level is the sender's to turn
   down and "play it quietly" is not a promise a receiver can keep. But quiet hours belong to the people
   who switched casting on, and a default that refuses makes the feature go dark at exactly the hours
   someone lying in bed reaches for it. So the default is now *allowed*, `false` is the opt-out, and it
   still refuses outright rather than pretending at quiet. An untouched session still ends after
   `[cast] max_minutes`.
5. **Pairing by default — right for a bedroom mirror?** **Landed as yes**: code on the glass, once per
   device, `cast, action forget` to undo. `anyone` is one line in `household/glassd.toml` for a
   living-room mirror on a LAN the household trusts.
6. **Where the fork lives, and under what licence.** Still open, and it now has a deadline: the moment
   the listener is installed, this mirror advertises a receiver built around UxPlay 1.71.1 to every
   phone on the LAN. Today the debt is small and specific (*Licence, and what we owe today*) — this repo
   has no licence file at all, which means nobody may use it, agents included, and the README should say
   out loud that the receiver is Debian's `uxplay`. It grows the moment we fork or patch — which is what
   a scaling fix (Phase 2d) would mean — and then the ordinary Apache-2.0 package attaches: notices,
   changed-file marks, the "based on UxPlay" identification, and a Corresponding Source with a recipe a
   non-developer could follow. Own repo, fork of UxPlay, or upstream PR is the owner's call; what isn't
   optional is doing any of it before this is someone else's family's mirror rather than Patrick's.
7. **Phase 3 (Chromecast) — build it?** Open, and blocked on 1: a receiver without device-auth
   material is a device that fails in someone's hand. The DLNA/UPnP `MediaRenderer` in Phase 3 is the
   part that needs no material and no permission, which is why it's the Android answer instead.

## Licence, and what we owe today

Worth stating plainly, because the honest answer is "less than this document's first draft thought, and
the reason is the child process".

**Nothing of UxPlay's source is in this repo.** `src/cast.rs` is glassd's own code — a supervisor, a log
parser, a state fold — and the receiver itself is the `uxplay` executable Debian installs on the Pi
(`[cast.airplay] command = "uxplay"`, `apt install uxplay`, one process talking to another over stdout
and a socket). That is a deliberate decision, not an oversight — *Architecture* keeps uxplay a child
process the household installs — and it keeps this section short: the repo carries no Apache-2.0 code
today and owes no notices for it, and anyone who wants to know where the receiver came from has to read
four words in our config.

What would change that is a fork or a patched build (Phase 2d's scaling patch being the likely reason
anyone gets there). Then the obligations are the ordinary Apache-2.0 ones and no heavier: keep `LICENSE`
and any `NOTICE`, keep the copyright headers in the files kept, mark the files changed, say "based on
UxPlay, changed in these files" wherever it's distributed, and be able to hand someone the Corresponding
Source of anything their mirror runs — the commit, the flags it was built with, and a recipe a
non-developer could follow.

**The copyleft neighbours stay one process boundary away, which is the whole trick.** GStreamer's
libraries are LGPL and its good plugins are GPL — including the `pulsesink` this config ships with.
Installed as Debian packages and run either as libraries in a separate process or, for the plugins, as
PipeWire itself, they create no obligation on `glassd` at all. Link them in-process and the argument
starts: static linking is a defensible answer for LGPL *libraries* and no answer whatsoever for GPL
*plugins*, and a GPL plugin inside `glassd` would make `glassd`'s source a derivative work of it. That
is a rule worth keeping even though UxPlay itself is Apache-2.0 and would happily allow the linking:
the plugins, not the receiver, are what would bite.

`rtaudio`, inside UxPlay's audio code, is MIT — a notice to keep if it is ever vendored, not a risk.

**What is actually owed now** is smaller and is still unpaid: this repo has no licence file (only
`vendor/bootstrap-icons/LICENSE`). "No licence" means nobody may use it at all, agents included, so it
needs one before any of this is published, and the README should say out loud that the mirror takes a
cast by running Debian's `uxplay`, so the next person knows where the receiver comes from.

## Sources

Read 2026-12-14, for the claims above. AirPlay and Cast are both undocumented protocols — every
one of these can stop working with an iOS or Chrome update, and shairport-sync's own README says as
much. Worth re-reading before Phase 3 in particular.

* [UxPlay](https://github.com/FDH2/UxPlay) README and `uxplay.1` (GPLv3) — AirPlay 2 Mirror + audio
  server; `-r {R|L}` rotate 90°, `-f {H|V|I}`, `-s wxh@r`, `-p n`, `-pin`/`-pw`/`-reg`/`-restrict`/
  `-allow`/`-block`/`-key`/`-m`, `-vs waylandsink`/`kmssink`/`-vs 0`, `-as pipewiresink`, `-al`,
  `-vsync`, `-vrtp`/`-artp`, `-dacp`, `-hls` (YouTube app only), `-custom`/`-rpi`, `-reset`/
  `-nofreeze`, `-mp4`/`-vdmp`/`-admp`; "Raspberry Pi 5 does not provide hardware H264 decoding (and
  does not need it)"; tested on Pi Zero 2 W / 3 B+ / 4 / 5; `lib/fairplay*` for the wrapped video key.
* [mikebrady/shairport-sync](https://github.com/mikebrady/shairport-sync) (MIT per file headers;
  `COPYING` points at the files) — AirPlay 1 and AirPlay 2 audio, **explicitly no video or photo
  streaming**; PipeWire/ALSA/Pipe/STDOUT output; metadata via pipe/UDP/MQTT/D-Bus/MPRIS; needs
  [nqptp](https://github.com/mikebrady/nqptp) (**GPL-2.0**) beside it for AirPlay 2 PTP timing.
* [emilsvennesson/vibecast](https://github.com/emilsvennesson/vibecast) (**MIT**) — Rust CastV2
  receiver with device authentication and mDNS, Linux aarch64 binaries, WebSocket player bridge on
  :8010, `certs.json` for device-auth material, and none shipped.
* [Making a Chromecast receiver (xakcop, 2023-09-27)](https://xakcop.com/post/shanocast/) — the
  `AuthChallenge`/`AuthResponse` walkthrough, Chrome's `enforce_nonce_checking = false`, and the
  48-hour `peer_certificate` + precomputed-signature replay that commercial receivers use.
  [Shanocast](https://github.com/rgerganov/shanocast) and Chromium's
  [Open Screen](https://chromium.googlesource.com/openscreen/+/HEAD/cast/docs/USING.md)
  (`standalone_receiver`, no official certificates) are the two implementations that follow.
* [Glassworks: "AirPlay 2 audio: can we be a multi-room AirPlay 2 speaker without FairPlay code or
  GPL?"](https://www.glassworks.dev/docs/notes/airplay2) (2026-12-05, untested desk research by
  someone else, but careful and recent) — the audio key arrives as a plain 32-byte `shk` in the
  SETUP bplist inside HomeKit-style pairing (SRP-6a transient pairing, PIN 3939, HKDF-SHA-512,
  ChaCha20-Poly1305) and nothing on the audio path decrypts FairPlay; `/fp-setup` is four fixed
  142-byte replies; the video key *is* FairPlay-wrapped (72-byte `ekey`), which is why UxPlay and
  RPiPlay carry playfair. `pyatv` (MIT) is a useful test sender.
* This repo: `glassd/src/video.rs` (`Cover`, `PANEL`, `claim_panel`, `release_panel`, `hand_back`,
  `launch`, `active`, `mpv_up`), `glassd/src/audio.rs` (the `queue`/`alerts` mixer and line 631's
  echo-canceller reference), `glassd/src/voice.rs` (the five `video::active()` gates, `ambient_minutes`
  idle→off), `glassd/src/screen.rs` + `[screen]` + `vc4.force_hotplug=1`, `page/turned.html` and
  `glassd/README.md` for why the panel isn't turned in kanshi and what `~/bin/glass-kiosk` starts,
  `glassd/src/hub.rs` + `page/frame.js` for screen reports, `PLUGINS.md`, `WIDGETS.md`,
  `household.md`, and `[video] mpv_before`/`mpv_after` in `glassd/glassd.toml`.
