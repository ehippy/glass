# Widgets on Glass

Every widget uses the same display model, scheduler, particle budgets and incremental
renderer. The main scene remains the focus. Widgets never draw HTML or execute sender code.

## Sizes: corners, the shelf and the center

Small widgets live in the four corners. Medium and wide ones live on **the shelf**, a band
across the lower screen (60–85% down, under the resting clock, above the bottom corners): two
medium halves (the left shelf and the right shelf), or one wide widget across both (the whole
shelf). A large widget is **the center**: the double-height place over the shelf (16–58% down,
across the glass) where the clock rests, or the music while it plays. Only the household puts a
widget there ("put the dinners in the center"); a sender's `large` is the whole shelf. While a
widget holds the center her conversation ring docks small at the bottom; with the clock or the
music there, her ring takes the middle to talk. The shelf and the center exist only while she
rests (the ambient clock) or talks. In conversation, while a scene is full screen, or while a timer's countdown is
the resting screen, shelf widgets fold into their small form in a corner, and kinds without one
(the forecast) step aside. A wide widget with only half the shelf free takes the half.

Each kind has a default size; senders may ask for another (`size`), and the household's choice
("make the forecast big") overrides both. The shelf has its own particle slice (6%), so it never
competes with the scenes or the corners.

| Kind | Default | Shelf | Small form |
| --- | --- | --- | --- |
| stat, countdown, message | small | (notes: medium, the full note paged) | itself |
| list | medium | up to 5 rows, status marks (in the row's agent's colour when it names one), right-aligned values; a row may carry a caps line over its words and another under its value, its own history (a line, or bars) and its picture | a row at a time, its number over its name |
| list, `dense` | medium | small type, rows wrapped (up to 3 lines), as many as fit | a row at a time |
| checklist | medium | up to 5 rows, done or not | "2/3" |
| progress | small | big percent, detail, a particle bar | percent with a short bar |
| trend | medium | latest value, range, a particle line or bars, a caps line for the window the numbers cover | latest value |
| meter | small | value inside a particle arc | value |
| now_playing | medium | title, artist, a band moving with the room's sound | title |
| gallery | wide | one uploaded picture at a time, whole, drifting slowly, its caption under it; the next every `seconds` (by the clock) with a crossfade | the picture beside its caption |
| forecast (built in) | wide | the seven days, Today first: label, high, particle icon (a corner fold shows what it's like out right now) | none |
| video (built in, `local/video`) | wide | the video glassd plays in the page, as big as the shelf allows at its shape | the picture, in its corner |

The video (glassd `[video]`, played in the page) is a widget while it isn't full screen: it starts
full screen (the "video" scene) unless the household gave it a place ("put the video in the top
right": its small form in that corner; "make the video big": the shelf; "show the video full
screen" takes it back). It has no words; its particles are wisps off its top and bottom edges,
thinning with distance, each colored by the picture right above or below it (palette 7 samples the
video in the particle shader), and none at its sides.

Built-ins that grow: two or more running timers become one timer list; the days ahead on the calendar (glassd `[agenda]`, an ICS link) is a list. What the
house's Sonos speakers play (glassd `[sonos]`) is `sender/sonos/now`, a now_playing widget in
the activity tier that comes and goes with the music. It is the one music widget: "hide the music
widget" turns it off everywhere, big art included, and "show the music art" turns it back on.
It carries the cover (`art`), which glassd serves from `/sonos/art`; a sender's `art` can only
be one of its own uploads (below), so the page never loads pictures from elsewhere.
Things 3's Today list (glassd `[things]`, through things.http) is `sender/things/today`, a
list of up to five to-dos with due dates, shown while there's anything left to do.
Readouts from the homelab's Prometheus (glassd `[prometheus]`, listed in `glassd/readouts.toml`)
are `sender/prometheus/<id>` stats, meters and trends; each can stay hidden until it's worth
seeing (`show_if`) and take the activity tier while something is happening (`busy_if`).
A reading that changes (progress, trend, meter) gets a small pluck where it is.

The debug widget (`sender/glass/debug`, glassd `debugfeed.rs`) shows what she's doing during a
voice turn, live: what she heard, each tool call as it starts (name and short arguments, running)
and as it comes back (its result cut short, ok or error, how long it took), then what she said.
Newest turn on top, each turn's rows in order, the last four turns kept. It's a `dense` list: small
type, each row wrapped to up to three lines, as many rows as the shelf holds (about nine short ones),
and all twelve full screen. It's a wide list, off until he asks: "show the debug widget" or "show what
you're doing" pins it on the shelf, "hide the debug widget" turns it off again; glassd hides it on
start unless he has chosen otherwise. Camera descriptions and secret-looking arguments (tokens,
passwords, keys) never show. The turn log (`logs/turns-*.jsonl`) keeps the whole record.

Pulse (glassd `[pulse]`) polls the Pulse dashboard (`[pulse] url`) every five minutes: `sender/pulse/playing`
shows the most-played recent game, `sender/pulse/thrust` lists up to three hot repos, and
`sender/pulse/fleet` takes the activity tier only for down, hot, disk-full or memory-full hosts.
A section error removes only its widget; readings expire after three poll intervals if Pulse
cannot be reached. Set its base `url` to "" to turn it off.

## Every fact once, and whole

Space on the glass is scarce, so the display follows a few rules (and senders should too):

- **One place per fact.** The outside temperature is the forecast's "Now" column; the
  Prometheus temps readout is inside only, and the weather corner steps aside while the
  forecast is up. Don't send a widget that repeats what a built-in already shows.
- **Whole or not at all.** A list folds into a corner only if every row fits there uncut
  (value up to 14 characters, text up to 16); otherwise it stays on the shelf and waits for its
  turn. Corner headlines wrap to a second line before anything gets an ellipsis.
- **Only when it says something.** Readouts that describe an idle state (a GPU at 0%, a stale
  speed) hide via `show_if`; the fleet alarm appears only when a host is unwell.
- **Nothing wasted.** What the shelf can't hold right now waits in a free corner in its small
  form, below the corners' own widgets; the forecast folds to "39° Overcast".
- **Long notes get room.** A note over ~120 characters takes the whole shelf; "show my notes"
  opens every note full screen in large type (it shrinks before it pages), and the corners
  clear while it's up.

## Full screen

Every widget also has a full-screen form, on request only ("show the AI server", "make the
batteries full screen", and the household's "close" ends it). Built-ins open their own scenes
(weather, notes); a sender's widget gets the generic layout for its kind: a
giant number for a stat or countdown, every row of a list or checklist with its status marks, the
whole trend as a particle chart with its high and low, a particle gauge with the reading inside,
a big percent over a particle bar. It updates live and closes if the widget goes away. Senders
may send up to 12 rows; corners and the shelf show the first five. Senders cannot open it.
"Rotate through the widgets" opens the rotation view: every live widget takes the whole glass
for a few seconds in turn (calendar last), until he closes it; the week board, notes and the
video keep their own full-screen views and stay out of the rotation.

## Tiers

| Tier | Contents | Policy |
| --- | --- | --- |
| Attention | Urgent notes, agent errors, local timers with ≤60 seconds left | Pinned; wins space first |
| Activity | Local timers, notice notes, sender countdowns | Local tasks pinned; external activity rotates when needed |
| Ambient | Weather, informational notes, sender stats, completed sender countdowns | Uses remaining space; rotates on overflow |

Senders may request `ambient` or `activity`. They cannot request `attention`. Priority 0–10
orders peers within a tier; it never outranks a higher tier or displaces pinned local tasks.
Tier controls visual allocation. Notes and local timers keep their existing voice, chime,
wake and alarm behavior in the daemon. External widgets remain silent even in activity.

There are four corner slots. Each permanently owns one quarter of the corner particle pool
(the pool is 12% of non-star particles). The scheduler preserves the slots of surviving
widgets. A new arrival, deletion or rotation affects only the slots whose occupants change.
The first placement uses semantic preferences: timer top-left, weather top-right,
notes bottom-left, sender stats bottom-right. Preferences are not exclusive ownership.

Overflow within a tier rotates every 20 seconds. A new peer waits for the current dwell;
changing a widget's data does not restart or advance rotation. Higher tiers can preempt a
lower tier immediately. If all slots belong to higher tiers, ambient data waits. The screen
off state hides everything. A full-screen timer/weather/agent scene hides its own mini widget.

## One model, three render kinds

`widget-system.js` adapts domain state into candidates with `id`, `kind`, `tier`, `priority`,
`preferred`, `pinned`, optional `deadline`, and `data`. It then assigns `slot` to visible
candidates. IDs distinguish local providers from `sender/<source>/<id>` records.

| Provider | Common kind | Data |
| --- | --- | --- |
| Weather | stat | value, label, optional weather icon |
| Local timer | countdown | formatted value, label, count of additional timers |
| Sender stat | stat | value, label |
| Sender countdown | countdown | formatted value, label |
| Notes and agent activity | message | headline, caption, source, state |

Corner widgets use a hybrid renderer: crisp sans-serif typography painted once on a
transparent, high-DPI canvas, then composited *inside* the picture over the particle bloom,
with particle icons and colored status marks. That crisp pass is warped by the same flow
field the swarm springs through, so a word's letters shiver, bulge, drift and settle with the
particles spelling it rather than sitting pinned to the page; it dims to the swarm's own
brightness, and holds off while a word's swarm is genuinely in flight — a snap and its blast,
a restart scatter, a widget arriving or moving slots with a new word to carry.
Headlines and values are bright; secondary labels use a quieter gray at a larger minimum
size. Countdown digits use equal-width character positions, so ticks do not shift the label
or the rest of the value. Long text is fitted or truncated to each slot's width. Typography
redraws only when widget content or placement changes. Off and empty slots clear the text
layer. Main information scenes and the conversation swarm remain particle-rendered. The
`?ink=0` page parameter puts the crisp pass back on a DOM canvas above the page, and
`?warp=0` stops the warping, to compare the two.

Domain state remains where its behavior belongs: timers own alarms, notes own delivery,
weather owns fetching, the sender store owns CRUD and TTL. These
are input providers to the same display system, not independent placement/rendering systems.

## Sender interface

Use the existing authenticated `/api/widgets/<source>/<id>` CRUD routes, MQTT transport,
quotas and persistence. Existing records need no migration: missing `tier` defaults to
ambient for stats and activity for countdowns. `tier` may be set explicitly to `ambient` or
`activity`; any other tier is rejected. A finished external countdown moves to ambient and
shows `Done` until its configured expiry. Expired records are removed by the daemon and
filtered by the display as well. Each caller's token only manages its own source.

Any widget may name an `icon` from [Bootstrap Icons](https://icons.getbootstrap.com) (MIT,
vendored at `vendor/bootstrap-icons/`, version 1.13.1). It's a name, never a link: glassd
rejects names that aren't in the sprite, and the page draws them from its own copy, in
particles beside a corner widget and crisp beside a shelf widget's caption. Help groups
(`glassd/abilities.toml`) use the same names.

**Pictures.** A sender with the `pictures` scope uploads its own (`PUT /api/pictures/<source>/<name>`,
the picture as the body) and names them as `"@<name>"`: a note's `art` (an agent's screenshot:
the note takes the whole shelf with the picture beside its words, and shows it above its body full
screen), a stat's, a story's or a list row's `art`, or a `gallery`'s pictures. glassd
(`uploads.rs`) re-encodes each as its own JPEG (1600 px at most), keeps it on disk beside
widgets.json (`widgets.uploads/`) so it survives a restart, and serves it at
`/uploads/<source>/<name>-<hash>.jpg`; a replaced picture gets a new path. A sender can only name
its own; a picture lasts its own `ttl` or as long as whatever shows it. On the glass a sender's
picture has no frame: its edges dissolve into the black, so it sits in the glass rather than on it.
In a corner a note keeps to its words (they run across the row); its picture waits for the shelf.

Examples and full field limits are in [the sender skill](skills/mirror/SKILL.md).

## Widget catalog

The mirror drawer, settings remote, and voice lookup share a catalog keyed by widget ID.
Catalog names describe the widget. Sender labels, track titles, headlines, and readings are
display content. The drawer groups widgets by purpose and shows source, availability, and
placement status separately. Say “Show widget templates” for examples, then “Back to widgets” to return.

## Checks

Run `node --test tests/widget-system.test.cjs` for tier precedence, overflow fairness, stable
slots, scene/expiry behavior and crisp, stable text rendering. Run
`cargo test --manifest-path glassd/Cargo.toml` for storage, validation and daemon behavior.

## Voice controls

The assistant has `list_widgets`, `configure_widget`, `rotate_widgets`, `put_widget` and `delete_widget` tools.
`configure_widget` exposes a single visibility operation, `show`: pin/place/show/add/move
requests all unhide and persistently pin the widget. Optional `slot` selects a corner;
omitting it retains the saved corner. `hide` removes it, `unpin` restores automatic
visibility, and `reset` restores defaults. `tier` adjusts priority. Legacy `pin`/`place`
actions are accepted internally as aliases for `show`, but are not exposed to the model.
Targets are `local/weather`, `local/timer`, `local/notes`, or a sender widget's
`sender/<source>/<id>` from `list_widgets`. Tier changes accept ambient/activity.

Household pin/hide/tier preferences are stored separately in `widgets.preferences.json` and
replayed over WebSocket on reconnect. Senders cannot overwrite them by updating their data.
Pins get activity space ahead of unpinned peers, but attention always wins. Hiding does not
conceal attention alerts. Screen-off and main-scene suppression still apply. Pins do not
renew a sender's TTL or manufacture missing timer/note/weather data. `reset` removes the
household override. `unpin` returns the widget to its automatic pin policy (local active
tasks remain pinned by default).

**Automatic, pinned, rotating.** An automatic widget is the mirror's to place: it shows when there's
room and takes turns with its tier when there isn't. A pin is a promise: it stays put and never
rotates out. Pins are placed newest first, so when they outgrow the corners or the shelf the one he
asked for last gets its place, an older wide shelf pin halves to share, and any pin left with no
room is named in `configure_widget`'s reply ("these pinned widgets stopped showing: ...") so she
says so and offers the choices: unpin or hide one, make one smaller, or let them take turns.
`rotate_widgets` is that last choice: a corner shared by named widgets, pinned or not, a turn every
`seconds` (5-3600, default 30), saved in `widgets.rotations.json` over glassd.toml's
`widget_rotations` for the same corner; `stop` ends it, including a configured one. The page's
screen report says why each widget it left out isn't showing.

`put_widget` uses the same store, validation and quotas as external CRUD. It accepts a
countdown duration in seconds and converts it to an absolute deadline; the countdown remains
silent. Alarm requests still use `set_timer`. `delete_widget` deletes only sender records;
use hide or the existing timer/note tools for built-in content.

## Full screen and conversation dock

Requested information has its own lifetime, independent of voice state. Help,
weather, clock and timer views remain full screen through listening, thinking,
speaking and ambient transitions. New requested information replaces what's full screen; “clear the
screen” (`dismiss_screen`) releases it. Screen-off clears it. Finished timer views are
removed when their data is gone. The active requested view is replayed on page reconnect.

While information is full screen, conversation uses a small unlabeled particle swarm
near the bottom. It shares the full-size animation code: rotating listening orb, thinking
ring with a chasing highlight, and waveform/spectrum-driven speaking ring. Its targets and
motion are centered locally, so voice animation never retargets content or widget particles.
A separate 2.5% particle budget supplies this swarm; the four widget slots retain their 12%.
Captions, when enabled, move above the swarm.

Ordinary `show` messages remain until dismissed/replaced, even if older callers send `hold`.
For an explicitly timed preview, send `transient:true` with `hold` seconds. Timer completion
is automatically transient: it briefly overlays the full-screen view, then restores the previous view.
When nothing is full screen, the existing full-size conversation animations remain.

## Resting center and large now playing

A widget he puts in the center (`configure_widget` with slot `center`) holds it over all of this.
Without one, the resting center defaults to **automatic**: live music gets large cover art, title
and artist; otherwise the ambient clock. Notes do not automatically take
it over. Household choices are independent of sender widgets and saved on the Pi in
`widgets.center.json`, then replayed to every connecting display.

Voice controls:

- “Make the album art big” opens an explicit large now-playing view.
- “Keep music in the center” pins it as the resting choice.
- “Keep the clock in the center” restores a sticky resting clock.
- “Rotate the clock and music” rotates every 30 seconds, skipping missing music.
- “Make the center automatic” restores automatic selection.
- Other choices and intervals can be requested through `configure_center`.

`configure_center` accepts `mode` (`auto`, `pinned`, `rotation`), `scenes` (one
scene when pinned, 1–6 when rotating), and `seconds` (15–3600, default 30).
Available scenes: `ambient`, `clock`, `now_playing`, `weather`, `notes`.
Missing music, weather, and notes are skipped; the ambient clock is the fallback.
`get_center` reads the saved choice; `get_screen` verifies the renderer.

Priority: screen-off wins; timer completion can overlay a requested view; explicit
“show me” views stay until dismissed or replaced; otherwise conversation and running
timers interrupt the resting choice. Dismiss a requested view with “clear the screen”
to return to the configured center. Corner widgets retain their own scheduler.

The authenticated display API exposes `GET /api/center` and `PUT /api/center`:

```json
{"mode":"rotation","scenes":["ambient","now_playing"],"seconds":30}
```

`POST /api/display` also accepts the settings with `"t":"center"`; the legacy
`rotate` flag maps to rotation or pinned mode. API and voice settings persist before
being broadcast. Browser local storage is only a fallback if no daemon is connected.
The large now-playing scene uses an unexpired visible widget and suppresses its
music corner. It never starts playback. Changing center settings does not dismiss
an explicitly requested view.
