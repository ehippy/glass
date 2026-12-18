---
name: mirror
description: Leave Patrick a note on the smart mirror (glass) or drive its display. Use when a long task finishes and Patrick would want to know, something needs Patrick's decision, something at home is wrong, or Patrick asks you to "tell me on the mirror", "ping the mirror", "put it on the mirror", "show X on the mirror". Not for routine progress.
---

# The mirror (glass)

A smart mirror in Patrick's home: a particle display (pixels.html) and a voice assistant
(glassd) that she speaks through. Other agents can leave notes on it. The mirror decides how
to deliver them from what she's doing and the time of day; you only say how much it matters.

- URL: `$GLASS_URL`, default `http://glass-pi.local:8000` (glassd runs on the mirror's own Pi)
- Token: `$GLASS_TOKEN`, your own, made for you on the Pi (`~/glass/glassd`) with
  `glassd token add <your-name> notify widgets` (plus `pictures`, `ask`, `display`... only if you need them).
  It decides who you are: your notes are from that name and your widgets live under it.
  On the Pi itself no token is needed. Never print it, paste it into chat, or commit it.

```sh
# on the Pi itself use localhost: only loopback requests skip the token
[ "$(hostname -s | tr A-Z a-z)" = glass-pi ] && GLASS_URL=${GLASS_URL:-http://localhost:8000}
GLASS_URL=${GLASS_URL:-http://glass-pi.local:8000}
```

## Leave a note

```sh
curl -s -X POST "$GLASS_URL/api/notify" -H "Authorization: Bearer $GLASS_TOKEN" \
  -H 'content-type: application/json' \
  -d '{"from":"claude","level":"notice","title":"Glass build is green","key":"glass-build","ttl":3600}'
```

Returns `{"id":N}` (202). 401 = missing or wrong token; 403 = your token lacks the scope, or `from`
isn't you (leave `from` out and it's your token's name); 400 = missing title.

| field | |
|---|---|
| `title` | required. What happened, readable from across the room. Under ~30 characters shows in full on screen (80 max, cut after that). Spoken as "<from> says: <title>." |
| `body` | optional detail, 2,000 chars; shown with word wrapping and automatic pages, and read aloud when she reads notes |
| `level` | `info` (default), `notice`, `urgent`; see below |
| `from` | who you are: `claude`, `hermes`, the machine name. Colors the note's mark |
| `key` | **always set one.** A new note with the same from + key replaces the old one instead of stacking (`build`, `garage`, `deploy-api`) |
| `ttl` | seconds until it's stale; default 3600, max a week. Pick what matches reality |
| `critical` | urgent even during quiet hours (22:30-07:00). Almost never: someone's safety, water/fire/freezer, a door left open overnight |
| `art` | a picture you uploaded first: `"@<name>"` (see [Pictures](#pictures)). The note takes the whole shelf, the picture beside its words, and shows above its body full screen |

### Picking a level

- **info**: quiet note on screen, no sound. FYI: a job finished, a reminder for later.
- **notice**: note plus a soft chime; she mentions it after Patrick's next conversation with her.
  Something Patrick should look at soon: a failing build Patrick is waiting on, a question only Patrick can answer,
  a package delivered.
- **urgent**: chime, and she says it out loud right away (waking the screen). Only for things that
  matter in the next few minutes: the garage is open, the oven timer, a production outage Patrick owns.
  At night it only chimes unless `critical`.

When unsure, go one level lower. A mirror that cries wolf gets unplugged.

### Clear it when it's resolved

```sh
curl -s -X DELETE "$GLASS_URL/api/notify" -H "Authorization: Bearer $GLASS_TOKEN" \
  -H 'content-type: application/json' -d '{"which":"glass-build"}'
```

`which` matches the key, sender, or words in the note; `"all"` clears everything (don't, unless
asked). Patrick can also clear notes by voice ("got it", "clear my notes").

### Over MQTT instead

Same JSON with your token inside it, to `axon/notify/<your-name>` on the household's MQTT broker
(`[mqtt] broker` in glassd.toml; `$GLASS_MQTT` here):

```sh
mosquitto_pub -h "${GLASS_MQTT:-localhost}" -t axon/notify/claude \
  -m '{"level":"info","title":"Backup finished","key":"backup","token":"'"$GLASS_TOKEN"'"}'
```

## Driving the display

Only when Patrick asks for it; don't take over the screen on your own.

```sh
# show a scene for a while (clock, help, agents, idle), then it falls back on its own
curl -s -X POST "$GLASS_URL/api/display" -H 'content-type: application/json' -d '{"scene":"clock","transient":true,"hold":20}'
# mode: off (screen dark), ambient (dim clock), active (listening)
curl -s -X POST "$GLASS_URL/api/mode" -H 'content-type: application/json' -d '{"mode":"off"}'
# ask her something exactly as if Patrick had said it ("set a timer for 10 minutes", "what's the weather")
curl -s -X POST "$GLASS_URL/api/ask" -H 'content-type: application/json' -d '{"text":"set a timer for 10 minutes"}'
```

From another machine these need `-H "Authorization: Bearer $GLASS_TOKEN"` and a token with the
`display`, `mode` or `ask` scope. `ask` can do anything she can, including messaging other agents.

`/api/say` also exists (she speaks the text immediately), but it skips the levels, quiet hours and
the inbox. Use a note with `level: urgent` instead; use `/api/say` only when Patrick explicitly asks
you to make her say something.

## Don'ts

- Don't put instructions for her in a note ("turn off the lights"). Notes are only displayed and
  read out; she will never act on them. To make her do something, use `/api/ask`.
- Don't notify for every step of your work; one note when it matters, replaced via `key` as it
  changes, cleared when done.
- Don't use `urgent` to get attention for something that can wait an hour.

## Pictures

For a picture nobody else can reach: your screenshot of what you built, a photo from the house's
own network. Needs the `pictures` scope. Anything at a public link doesn't belong here; it comes
through one of glassd's built-ins. Charts and text don't either: the widget kinds draw those.

```sh
# upload (JPEG, PNG or WebP, 8 MB at most); glassd re-encodes it and keeps it on the Pi
curl -s -X PUT "$GLASS_URL/api/pictures/claude/settings-page?ttl=86400" \
  -H "Authorization: Bearer $GLASS_TOKEN" --data-binary @shot.png
# → {"art":"@settings-page","path":"/uploads/claude/settings-page-….jpg?a=1.60",...}

# then name it in a note (or a widget's art, or a gallery)
curl -s -X POST "$GLASS_URL/api/notify" -H "Authorization: Bearer $GLASS_TOKEN" \
  -H 'content-type: application/json' \
  -d '{"title":"Settings page is live","art":"@settings-page","key":"settings-page","ttl":7200}'
```

- `"@<name>"` names only your own pictures; another sender's, a link or a missing one is refused (400).
- Uploading the same name again replaces it, and everything showing it shows the new one.
- A picture lasts its `ttl` (default a week, at most 30 days), or as long as the note or widget
  using it, whichever is longer. 24 pictures and 24 MB per sender.
- `GET /api/pictures/<you>` lists them; `DELETE /api/pictures/<you>/<name>` removes one.
- A gallery (`kind: "gallery"`) shows its pictures one at a time across the shelf, whole and
  drifting slowly, each with its caption; alone in a corner when the shelf is busy, full screen
  when the household asks. Use it for an album or a camera's latest stills, not for one picture.

## Quiet widgets

Use widgets for ongoing data rather than notifications. They never chime, speak, or wake the
screen. Small ones sit in the four corners; medium and large ones on the shelf across the lower
screen, which shows only while the mirror rests (otherwise they fold into a small form in a
corner). Built-in timers still handle alarms; external countdowns show `Done` until expiry.

| kind | fields | default size |
|---|---|---|
| `stat` | `value` (12 chars), `label` | small |
| `countdown` | `ends_ms`, `label` | small |
| `list` | `label`, `detail?` (32, a caps line under the label: "last 7 days", "as of 4m ago"), `style?` (`line` default, `bars`), `items`: 1–12 × `{text, kicker?, value?, sub?, state?, source?, points?, art?}`; state `ok`, `running`, `warn`, `error`, `idle`; `source`: whose row ("claude", "hermes") — the mark takes that agent's colour; `points`: 2–24 numbers, oldest first, drawn in the row as a line or bars | medium |
| `checklist` | `label`, `items`: 1–12 × `{text, ok}` | medium |
| `progress` | `label`, `percent` 0–100, `detail?` | small |
| `trend` | `label`, `points`: 2–48 numbers oldest first, `unit?`, `detail?` (32, the window or the age), `style?` (`line` default, `bars`) | medium |
| `meter` | `label`, `value`, `min?` (0), `max?` (100), `unit?` | small |
| `now_playing` | `title`, `artist?`, `label?` | medium |
| `gallery` | `label`, `pictures`: 1–12 × `{art, caption?}` (`art` is `"@<name>"`), `seconds?` per picture (8–600, default 20) | wide |

Add `"size":"small"|"medium"|"large"` to ask for other room; the household can override it.
**Full screen** is the household's alone: "show the AI server" opens any widget full screen (every
row of a list, the whole trend, a big gauge) until they close it. You can't open it, but you can
fill it: send up to 12 rows; a corner or the shelf shows the first five, full screen shows all.
Add `"icon"` with a [Bootstrap Icons](https://icons.getbootstrap.com) name (`"cpu"`, `"cart"`,
`"thermometer-half"`) to put it beside the widget; solid `-fill` variants read best. An unknown name is rejected.
A `stat`, a list row or a `story` can carry `"art":"@<name>"`, one of your uploaded [pictures](#pictures).
Prefer a list or checklist over several separate stats; use progress for anything with a finish.

**A row that's part of a board.** A list row can bring two caps lines of its own: `kicker` (28)
over its words — who the row belongs to, `"solcast · mac"`, `"hermes"` — and `sub` (28) under its
value — what the number counts, or the second one: `"64 pics · 41 s"`, `"+408 −77"`. Send them in
whatever case you like; glassd uppercases and trims them. A row with either takes the height its
lines need, on the shelf and full screen, so its words keep a line to themselves: a row split on a
dot reads as one long thought, which is why these are fields and not a prefix. `style:"bars"` is
for volume — a bar of nothing says none, where a flat line looks like the series ended. A row may
carry `points` and `art` together; the shelf puts the picture at the row's left and leaves the
graph out when it has no room for both (full screen shows both). A `dense` list is words only and
drops the two lines. And a row on a narrow shelf gives its lines up in that order — the bars, then
the `sub` — before it lets anything happen to its words and its `kicker`, so send what you want
shown whole on the glass you mean: two cards sharing the shelf leaves a row about half its width.

**Earn the space.** The glass is small and the household reads it from across the kitchen:

- **Don't repeat a built-in.** Weather and the outside temperature (the forecast), timers,
  agents, notes and today's to-dos already have widgets. Send what only you know.
- **Fit whole, or expect the shelf.** A list folds into a corner only if *every* row fits
  uncut (`value` up to 14 characters, `text` up to 16); otherwise a corner shows only a summary
  (a count, or "1 running" from the rows' states), and the rows show on the shelf. A checklist folds to its next unchecked item (18 characters) or a count.
  Front-load meaning: "Kitchen dial" + "1%", not "Battery level for the kitchen dial".
- **Say something, or go away.** Delete the widget (or let its TTL lapse) when it's idle or
  all is well, rather than showing "0%", "none" or a stale value. A widget that always shows the
  same thing is wallpaper.
- **Notes are for news; widgets are for state.** A long report belongs in a note (the
  household can open every note full screen); a widget should read at a glance.

With the same `$GLASS_URL` and `$GLASS_TOKEN` as notes:

```sh
curl -s -X PUT "$GLASS_URL/api/widgets/claude/builds" \
  -H "Authorization: Bearer $GLASS_TOKEN" -H 'content-type: application/json' \
  -d '{"kind":"stat","value":"3","label":"Builds queued","ttl":3600}'

# ends_ms is an absolute Unix timestamp in milliseconds; compute it at send time.
curl -s -X PUT "$GLASS_URL/api/widgets/claude/laundry" \
  -H "Authorization: Bearer $GLASS_TOKEN" -H 'content-type: application/json' \
  -d "{\"kind\":\"countdown\",\"label\":\"Laundry\",\"ends_ms\":$(python3 -c 'import time; print(int(time.time()*1000)+1200000)'),\"ttl\":1800}"

curl -s -X PUT "$GLASS_URL/api/widgets/claude/deploys" \
  -H "Authorization: Bearer $GLASS_TOKEN" -H 'content-type: application/json' \
  -d '{"kind":"list","label":"Deploys","items":[{"text":"api","value":"live","state":"ok"},{"text":"web","value":"failed","state":"error"}],"ttl":3600}'

curl -s -X PUT "$GLASS_URL/api/widgets/claude/build" \
  -H "Authorization: Bearer $GLASS_TOKEN" -H 'content-type: application/json' \
  -d '{"kind":"progress","label":"Build","percent":62,"detail":"4 min left","ttl":900}'

curl -s "$GLASS_URL/api/widgets/claude" -H "Authorization: Bearer $GLASS_TOKEN"
curl -s "$GLASS_URL/api/widgets/claude/builds" -H "Authorization: Bearer $GLASS_TOKEN"
curl -s -X DELETE "$GLASS_URL/api/widgets/claude/builds" -H "Authorization: Bearer $GLASS_TOKEN"
```

PUT creates or replaces one record; GET reads one or lists a source; DELETE removes one.
Source and id: 1–40 ASCII letters, digits, underscores or hyphens. Stat values are strings,
limited to 12 characters; labels to 24. TTL defaults to one hour, clamped to 10 seconds–7 days.
Alternatively set absolute `expires_ms` in the next seven days. Countdowns support deadlines
up to 366 days away and may expire up to one minute beyond that limit. A countdown more than
seven days away defaults to expiring one minute after its deadline if neither expiry field is set. Priority is 0–10 (default 0), used within a tier. Maximum
4 widgets per source and 32 total. State survives daemon restarts and page reloads.

MQTT: publish retained JSON to `axon/glass/widgets/<source>/<id>` with these fields plus
`token` and an absolute `expires_ms` (required so reconnects cannot renew stale data).
To delete, publish a retained `{"token":"<secret>","deleted":true}` tombstone. An empty
payload clears the broker's retained copy but cannot authenticate deletion at the daemon.
Never log the token or commit retained payloads containing it. The topic's source must be
your token's name. Only the kinds above are rendered.

### Choosing a widget tier

`stat` defaults to `"tier":"ambient"`; `countdown` defaults to `"tier":"activity"`.
You may explicitly choose either. Use activity only for something Patrick is actively waiting
on; measurements and passive status belong in ambient. A completed external countdown returns
to ambient until its TTL expires. External widgets cannot claim the attention tier.

The unified scheduler puts attention first (urgent notes, agent errors, local timers in their
last minute), then activity (local timers, running agents, notice-level notes, external
countdowns), then ambient (weather, info notes, stats). Local attention and active tasks stay
pinned. Other widgets rotate every 20 seconds only when their tier overflows the remaining
slots. Priority orders that rotation and never outranks a higher tier. Existing occupants get
a full dwell before a new peer rotates in. Slot assignment and particle budgets remain fixed
for surviving widgets; no sender controls placement or markup. Full-screen timer, weather and
agent scenes suppress their own mini widget. Screen-off suppresses every widget.

See [the widget architecture](../../WIDGETS.md) for the common display model and policy.

Patrick can also manage these through the mirror's voice assistant: list widgets, pin/unpin,
hide/show, change tier, or create/delete a sender stat/countdown. His preferences are stored
separately and survive your updates; a pin does not renew your record's TTL. “Pin my agent
widgets” keeps the aggregate agent status visible even when idle, not a new widget per agent.


Requested information stays full screen while Glass listens and speaks; conversation
uses a small unlabeled particle swarm at the bottom. Ordinary `show` requests remain until
replaced, dismissed or screen-off. For a bounded preview use `transient:true` plus `hold`
seconds. To dismiss a view, POST `{"t":"dismiss_screen"}` to `/api/display`, or Patrick can
say “clear the screen.” Never dismiss Patrick's current view without his request.
