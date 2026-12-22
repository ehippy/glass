'use strict';
// The resting screen's weather and second hand, and build(): every scene's targets.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- the resting screen's weather and second hand ----------
// glassd sends the sky every 15 minutes ({t:'sky', icon, wind mph, wind_dir degrees from}); behind
// the clock, a dim field of particles falls, drifts or hangs to match. Null = no news: a few motes.
let skyNow = null;
function skyField(){
  const k = skyNow ? skyNow.icon : null;
  const wind = skyNow ? Math.min(skyNow.wind || 0, 40) / 40 : 0, dir = (skyNow ? skyNow.wind_dir || 0 : 0) * Math.PI / 180;
  // wind from the west (270) blows to the right
  const vx = -Math.sin(dir) * (0.05 + wind * 0.3);
  // run: particles per drop (rain falls in short streaks)
  if (k === 'rain') return {frac: 0.10, vx: vx * 0.5, vy: -1.0, run: 5, turb: 0.002};
  if (k === 'storm') return {frac: 0.13, vx: vx * 0.8, vy: -1.35, run: 6, turb: 0.003, lightning: true};
  if (k === 'snow') return {frac: 0.09, vx: vx * 0.35, vy: -0.11, run: 1, turb: 0.02};
  // run 1.5: single particles gathered into layers
  if (k === 'fog') return {frac: 0.14, vx: vx * 0.2 + 0.01, vy: 0, run: 1.5, turb: 0.03};
  if (k === 'cloud') return {frac: 0.05, vx: vx * 0.25 + 0.01, vy: 0, run: 1.5, turb: 0.02};
  if (k === 'partly') return {frac: 0.03, vx: vx * 0.25 + 0.01, vy: 0, run: 1.5, turb: 0.02};
  return {frac: 0.012, vx: 0.006, vy: 0, run: 1, turb: 0.015};   // clear: a few slow motes
}
// flag 15 with z >= 1: drift (xy) and particles per drop (z); the shader does the rest
function weatherField(i0, i1, sky){
  for (let i = i0; i < i1; i++){ buf[i*4] = sky.vx; buf[i*4+1] = sky.vy; buf[i*4+2] = sky.run; buf[i*4+3] = 15 + 16 * PAL.mist; }
}
// a small spark orbiting the clock once a minute (flag 14: center xy, radius in z)
function secondHand(i0, i1, [cx, cy]){
  for (let i = i0; i < i1; i++){ buf[i*4] = cx; buf[i*4+1] = cy; buf[i*4+2] = 0.40; buf[i*4+3] = 14; }
}
// brightness through the day: full by day, easing down from 9 pm, a dim night, and a slow
// sunrise that follows the real one (glassd's sky carries it): from an hour before the sun
// comes up to half an hour after. Until the sky arrives, 5:30 to 7:30.
function nightFactor(){
  const d = new Date(), h = d.getHours() + d.getMinutes() / 60;
  const ramp = (x, a, b) => Math.min(1, Math.max(0, (x - a) / (b - a)));
  if (h >= 21) return 1 - 0.55 * ramp(h, 21, 23);
  const rise = /^(\d\d):(\d\d)$/.exec((skyNow && skyNow.sunrise) || '');
  const r = rise ? +rise[1] + rise[2] / 60 : 6.5;
  if (h < r - 1) return 0.45;
  return 0.45 + 0.55 * ramp(h, r - 1, r + 0.5);
}

function build(name){
  const a = aspect;
  stars();
  if (name === 'ghost'){
    ghostPortrait();
  } else if (name === 'idle'){
    const tc = textCanvas(); cornerClock(tc); const pts = harvest(tc);
    plan([
      [0.05, (i0, i1) => fillFrom(i0, i1, pts, tc, 0.0015)],
      [1.00, (i0, i1) => ball(i0, i1, 0.26, 0.05, 1)]
    ]);
  // conversation states show exactly one element each: orb (listening), spinner ring (thinking), voice ring (speaking)
  } else if (name === 'listen'){
    // the orb, driven by the mic
    plan([
      [0.24, (i0, i1) => ball(i0, i1, 0.075, 0.25, 2)],
      [0.42, (i0, i1) => shell(i0, i1, 0.10, 0.24, 1)],
      [1.00, (i0, i1) => ball(i0, i1, 0.17, 0.9, 1)]
    ]);
  } else if (name === 'speak'){
    // her voice: one ring, shaped by the live spectrum and the live waveform together. Same particles
    // as the thinking ring (the first quarter), so one becomes the other without anything flying in.
    plan([
      [0.25, (i0, i1) => ring(i0, i1, 0.27, 0.035, 5)],
      [1.00, (i0, i1) => away(i0, i1)]
    ]);
  } else if (name === 'ambient'){
    // resting: a quiet clock; everything else leaves the screen
    const tc = textCanvas(), g = tc.g, s = clockStrings();
    type(g, 'display'); g.fillText(s.small, tc.CW / 2, tc.CH * 0.40);
    type(g, 'caps'); g.fillText(s.date, tc.CW / 2, tc.CH * 0.40 + 70);
    const pts = harvest(tc), sky = skyField();
    plan([
      [0.16, (i0, i1) => holiCenter ? away(i0, i1) : fillFrom(i0, i1, pts, tc, 0.0015)],   // a holiday look can take its place
      [0.004, (i0, i1) => holiCenter ? away(i0, i1) : secondHand(i0, i1, toSim(tc.CW / 2, tc.CH * 0.40 + 30, tc.CW, tc.CH))],
      [sky.frac, (i0, i1) => weatherField(i0, i1, sky)],
      [1.00, (i0, i1) => away(i0, i1)]
    ]);
  } else if (name === 'now_playing' || name === 'center_widget'){
    away(0, SCENE_END);
  } else if (name === 'off'){
    // all but the holiday look: it fades by itself (holiOn, frame.js), and nothing would lay it out
    // again when the glass wakes
    away(0, HOLI_START); away(HOLI_START + HOLI_N, N);
  } else if (name === 'think'){
    // the voice ring, silent, with a bump circling it while she works out what to say
    // only a quarter of the swarm, so the ring isn't saturated and the bunched spot visibly glows
    plan([
      [0.25, (i0, i1) => ring(i0, i1, 0.27, 0.035, 3)],
      [1.00, (i0, i1) => away(i0, i1)]
    ]);
  } else if (name === 'widget'){
    // the widget's icon large, and its graphic: a trend line, a meter arc, a progress bar
    renderBig();
    const w = bigWidget(), L = bigLayout(), parts = [];
    const stroke = fn => (i0, i1) => { const tc = textCanvas(), g = tc.g; g.strokeStyle = g.fillStyle = '#fff'; g.lineCap = g.lineJoin = 'round'; fn(g); fillFrom(i0, i1, harvest(tc), tc, 0.001); };
    if (w && hasIcon(w.icon)) parts.push([0.04, stroke(g => drawIcon(g, w.icon, L.icon[0], L.icon[1], L.icon[2]))]);
    if (w && w.kind === 'trend' && (w.points || []).length > 1){
      const t = L.trend, pts = w.points;
      if (w.style === 'bars'){
        // the same window, filled from its own baseline: bars say how much, a line says how it went
        const lo = Math.min(0, ...pts), span = Math.max(Math.max(...pts) - lo, 1), slot = t.w / pts.length;
        const bw = Math.max(3, Math.min(30, slot * 0.6));
        parts.push([0.30, stroke(g => pts.forEach((p, k) => {
          const up = (p - lo) / span * t.h, x = t.x + slot * (k + 0.5);
          g.fillRect(x - bw / 2, t.y + t.h - Math.max(3, up), bw, Math.max(3, up));
        }))]);
      } else {
        const lo = Math.min(...pts), hi = Math.max(...pts), span = hi - lo || 1;
        const xy = pts.map((p, k) => [t.x + k / (pts.length - 1) * t.w, t.y + t.h - (p - lo) / span * t.h]), last = xy[xy.length - 1];
        parts.push([0.30, stroke(g => { g.lineWidth = 4; g.beginPath(); xy.forEach(([x, y], k) => k ? g.lineTo(x, y) : g.moveTo(x, y)); g.stroke();
          g.beginPath(); g.arc(last[0], last[1], 9, 0, Math.PI * 2); g.fill(); })]);
      }
    }
    // a list's rows with history: their graphs, beside the words (see bigRows for where the rows are)
    if (w && w.kind === 'list'){
      const R = bigRows(w, L), x0 = L.x + L.w * (R.art ? 0.5 : 0.45), x1 = L.x + L.w * 0.74;
      w.items.slice(0, R.fit).forEach((it, k) => {
        if (!(Array.isArray(it.points) && it.points.length > 1)) return;
        // a plain row's graph sits where it always has, its band's top 24 below the row; a board
        // row is tall enough that the graph centres on it instead
        const top = R.pitch === 48 ? R.top + k * R.step + 24 : R.top + k * R.step + R.pitch / 2 - 13;
        parts.push([0.05, stroke(g => strokeSeries(g, w, it.points, x0, x1, top, 26, 3, 4))]);
      });
    }
    if (w && w.kind === 'meter'){
      const m = L.meter, a0 = Math.PI * 0.80, sweep = Math.PI * 1.40, lo = +(w.min ?? 0), hi = +(w.max ?? 100);
      const f = Math.max(0, Math.min(1, (w.value - lo) / ((hi - lo) || 1)));
      // a faint full track, and the reading over it
      parts.push([0.12, stroke(g => { g.lineWidth = 2; g.beginPath(); g.arc(m.cx, m.cy, m.r, a0, a0 + sweep); g.stroke(); })]);
      parts.push([0.30, stroke(g => { g.lineWidth = 16; g.beginPath(); g.arc(m.cx, m.cy, m.r, a0, a0 + sweep * Math.max(0.01, f)); g.stroke(); })]);
    }
    if (w && w.kind === 'progress'){
      const b = L.bar;
      parts.push([0.08, stroke(g => { g.lineWidth = 2; g.beginPath(); g.moveTo(b.x, b.y); g.lineTo(b.x + b.w, b.y); g.stroke(); })]);
      parts.push([0.20, stroke(g => { g.lineWidth = 14; g.beginPath(); g.moveTo(b.x, b.y); g.lineTo(b.x + Math.max(4, b.w * w.percent / 100), b.y); g.stroke(); })]);
    }
    plan([...parts, [1.00, (i0, i1) => away(i0, i1)]]);
  } else if (name === 'notes'){
    // a mark per note in its sender's color (urgent ones as the alert triangle); the words are crisp (renderNotes)
    renderNotes();
    const share = 0.05;
    plan([...notesMarks.map(m => [share, (i0, i1) => {
      const tc = textCanvas(), state = m.note.level === 'urgent' ? 'error' : m.note.level === 'notice' ? 'running' : 'idle';
      drawAgentGlyph(tc.g, m.note.from, state, m.x, m.y, 9);
      fillFrom(i0, i1, harvest(tc), tc, 0.0012); tint(i0, i1, agentColor(m.note.from, state));
    }]), [1.00, (i0, i1) => away(i0, i1)]]);
  } else if (name === 'widget_layout' || name === 'weather_week' || name === 'wiki' || name === 'picture' || name === 'widget_catalog'){
    away(0, SCENE_END);
  } else if (name === 'weather'){
    // a big friendly icon over the temperature, conditions underneath
    const w = weatherNow, tc = textCanvas(), g = tc.g;
    drawWeatherIcon(g, w.icon, tc.CW / 2, tc.CH * 0.29, tc.CW * 0.42);
    // hero, at the size that fits between the icon and the conditions
    type(g, 'hero', 118); g.fillText(`${w.temp}\u00B0`, tc.CW / 2 + 12, tc.CH * 0.53);
    type(g, 'title');
    g.fillText(((w.when === 'tomorrow' ? 'TOMORROW \u00B7 ' : '') + w.label).toUpperCase(), tc.CW / 2, tc.CH * 0.64);
    g.fillText(`H ${w.hi}\u00B0   L ${w.lo}\u00B0` + (w.rain >= 20 ? `   ${w.rain}% RAIN` : ''), tc.CW / 2, tc.CH * 0.68);
    const pts = harvest(tc);
    plan([[1, (i0, i1) => fillFrom(i0, i1, pts, tc, 0.0015)]]);
  } else if (name === 'timer'){
    // countdown inside a ring that drains clockwise (see layoutTimer)
    layoutTimer(true);
  } else if (name === 'clock'){
    const tc = textCanvas(), g = tc.g, s = clockStrings();
    type(g, 'hero');  g.fillText(s.hh, tc.CW / 2, tc.CH * 0.35);
    type(g, 'caps');  g.fillText(s.date, tc.CW / 2, tc.CH * 0.465);
    type(g, 'hero');  g.fillText(s.mm, tc.CW / 2, tc.CH * 0.58);
    const pts = harvest(tc);
    plan([[1, (i0, i1) => fillFrom(i0, i1, pts, tc, 0.002)]]);
  } else if (name === 'video'){
    // the video glassd plays in the page, edge to edge, wisps off its top and bottom
    const gv = window.glassVideo, hw = a, hh = Math.min(0.9, hw / ((gv && gv.aspect) || 16 / 9));
    feedRect = [0, 0, hw, hh];
    plan([
      [0.22, (i0, i1) => wisps(i0, i1, 0, 0, hw, hh)],
      [1.00, (i0, i1) => away(i0, i1)]
    ]);
  }
  buildWidgets();
  syncConversationDock(true);
  return buf;
}
