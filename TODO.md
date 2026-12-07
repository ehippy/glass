# To do

Parked mirror work, in no particular order. Start one only when Patrick picks it; strike items
through (or delete them) as they land.

- **Kiddodash "today" view.** The day from kiddodash (`~/Projects/kiddodash`) on the glass. Check
  the scope with Patrick first: an earlier call ruled out kid-schedule widgets ("I know that stuff
  in my bones").
- **More art.** Pictures are done (79ad6b7). Left: particle portraits, pictures sent by agents, and
  video art. Widgets never render sender HTML or images (see [WIDGETS.md](WIDGETS.md)), so this needs
  a page-owned design.
- **Voice control of sound in and out.** List the speakers and mics, and switch either by voice.

- **Camera hand gestures.** Probably the camera's main job. Hand tracking (21 points, MediaPipe
  style) on the Hailo HAT, used from across the room: a ring cursor follows the hand, pinch to press,
  pinch and hold to drag widgets, twist an open hand for volume, a hint line on screen. Show the
  cursor only while a hand is raised and facing the mirror.

- discuss running hermes proper on the pi as the local smart agent that like actively improves and works on the glass' code.

- **Danbooru pictures.** Other picture sources landed (Openverse, the Art Institute of Chicago, NASA,
  a page's own picture; 173f21b). Danbooru remains; settle its rating filter first, since the glass
  is in a shared room.

- **Weather radar.** Seven-day forecast implemented. Radar remains open.

- **Connect the alarm to Morning.** The phone can arm Morning for the next walk-up. Connect the household alarm to the scene-arm endpoint once the alarm source is identified.

- **Glass self-improvement.** Ask Glass by voice to add a feature. Glass hands the request to a coding agent to implement, test, and deploy to the mirror, then reports when the feature is live.

- **Scenes own every slot.** Scenes place widgets in the center and on the shelf, not only
  the four corners — e.g. the technical scene: glass health on the shelf, debug in the center, fleet
  in a corner. Needs the yielding rule: video and urgent notes vs scene-owned slots, and restoring
  the household view when the scene ends. (Patrick 2026-12-05)

- **Scene list.** A real way to see the saved scenes and what's in each, not just the spoken name
  list. Form to settle with Patrick: a fuller spoken/visual answer, a browsable page, or a widget.
  (Patrick 2026-12-05)

## Done

- **geekpadeats on the mirror.** Tonight, the week's meals and the cart on the glass; by voice the
  kitchen chat ("we're out of tortillas", "put tacos on Thursday") and the live King Soopers cart
  (add, remove), through geekpadeats' new API writes (cf456a1). Checkout stays Patrick's.

- **Saved scenes.** Save and run named layouts with brightness and duration. Morning shows the clock, weather, and first appointment. Scenes can be armed for a single walk-up through the phone or API, and by voice she lists, runs, saves (from the current corners) and arms them (a6bafe4).

- **Pictures by voice.** "Show me a picture of X" fills the glass: a Wikipedia article's picture, Openverse photos, Commons, the Art Institute of Chicago, NASA, or a link (a picture or a page's own). Captioned and credited, no glitches over it (71f33b4, 173f21b).
- **Headlines as stories.** RSS stories across the shelf with the cover, headline and summary, and full screen (610a0a2, 1773d27).
- **Camera.** Presence wake with quiet hours and a ten-minute vacancy timeout. On-demand 1080p previews with autofocus and low-light exposure, plus adjustable descriptions focused on people and noteworthy objects.
- **Seven-day forecast.** Daily highs, lows, conditions, and precipitation chances.
- **Sonos artwork and Bedroom preference.** Each group has its own cover and the group containing Bedroom is preferred.

- **Wikipedia lookup.** Ask about a topic by voice and get a short spoken summary. Show the article title and its picture (a real one from the page when the lead is only a logo). No links: nothing on the glass is clickable.

- **Widget layout diagram.** Show an outline of the mirror with each widget slot drawn in place and labeled with its name, including empty slots.

- **Glass system health widget.** CPU, temperature, memory and free disk every 5 s: ring gauges with sparklines on the shelf and full screen, sparklines alone in a corner (across the row when the other corner is free). Flags thermal throttling and low disk space.

- **Rotating widget slots.** Let a slot cycle through a chosen group of widgets, such as the bottom-left corner rotating through temperature readouts.

- **iPhone settings remote.** Host a touch-friendly configuration page for Glass so you can adjust settings like widget placement, saved scenes, and quiet hours from your phone.

- ~~Web page views with favorites~~: `glassd/web.toml`; "show the inference dashboard", "close the
  dashboard". Grafana needs allow_embedding = true before it will show.

- ~~Random video~~: "play something", "a random movie", "a random episode of the Simpsons".
- ~~Sonos across the house~~: every other room playing gets a small card beside the main one.

- ~~Separate voice and media volume~~: "mute the video" / "unmute", and her own voice level
  ("talk quieter", "speak up") under the speaker's.

- ~~Network indicator~~: `glassd/src/net.rs` and the `local/network` widget (5aeb0b4).
