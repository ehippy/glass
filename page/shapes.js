'use strict';
// Particle pools, palette and shapes, the type scale, live data, agent marks and timers.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- scene targets ----------
const rnd = Math.random;
function gauss(){ let u = 0, v = 0; while (!u) u = rnd(); while (!v) v = rnd(); return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v); }
const STARS = Math.floor(N * 0.04);
const END = N - STARS;
// The last slice before the stars belongs to widgets (small particle readouts in the corners);
// scenes fill everything below it.
const WIDGET_N = Math.floor(END * 0.12);
const DOCK_N = Math.floor(END * 0.025);
const WIDGET_START = END - WIDGET_N;
// Effects: eight rows of particles JS places and launches directly (see fxPlace), two channels.
// Row-aligned so they can be written straight into the simulation textures.
const FX_N = TEX * 8;
// The shelf (larger widgets across the lower screen while she rests) has its own slice, so it
// never competes with the scenes.
const SHELF_N = Math.floor(END * 0.06);
// Holiday looks (holiday.js) have a slice of their own too, row-aligned like the effects, so a
// look goes up and comes down without disturbing a scene.
const HOLI_N = TEX * 12;
const FX_START = Math.floor((WIDGET_START - DOCK_N - SHELF_N - FX_N - HOLI_N) / TEX) * TEX;
const HOLI_START = FX_START + FX_N;
const SHELF_START = HOLI_START + HOLI_N, DOCK_START = SHELF_START + SHELF_N;
const SCENE_END = FX_START;
// Particle colors. Agents use Axon's own palette (axon-native/src/hud.rs agent_color):
// Claude Code sessions terracotta, Hermes yellow, the mirror white, anything else a neutral
// lilac, errors red.
const PAL = {white: 0, error: 1, claude: 2, hermes: 3, agent: 4, mist: 5};
const PALETTE = [[1, 1, 1], [1, 60 / 255, 60 / 255], [218 / 255, 119 / 255, 86 / 255], [240 / 255, 190 / 255, 40 / 255],
                 [170 / 255, 170 / 255, 190 / 255], [0.82, 0.86, 0.95], [1, 1, 1], [1, 1, 1],
                 // 8-15: the holiday look's own colors (holiday.js sets them)
                 [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]];
const PALETTE_FLAT = new Float32Array(PALETTE.flat());
function agentColor(source, state){
  if (state === 'error') return PAL.error;
  const s = source.toLowerCase();
  // the mirror itself is white: its swarm's own particle color
  if (s === 'mirror') return PAL.white;
  // Axon's view names sessions "claude · glass", "hermes"...: the agent comes first
  const agent = s.split(/[\s\u00b7]+/)[0];
  return agent === 'pixelforge' || agent === 'promptforge' || agent === 'claude' ? PAL.claude : agent === 'hermes' ? PAL.hermes : PAL.agent;
}
// Gives particles [i0, i1) a palette color (their targets keep their flags).
function tint(i0, i1, idx){
  for (let i = i0; i < i1; i++) buf[i*4+3] = (buf[i*4+3] % 16) + 16 * idx;
}
const buf = new Float32Array(N * 4);

function plan(parts){
  let c = 0;
  for (let k = 0; k < parts.length; k++){
    const [f, fn] = parts[k];
    const n = (k === parts.length - 1) ? SCENE_END - c : Math.floor(SCENE_END * f);
    fn(c, c + n); c += n;
  }
}
function stars(){
  for (let i = END; i < N; i++){
    buf[i*4]   = (rnd()*2 - 1) * aspect * 1.08;
    buf[i*4+1] = (rnd()*2 - 1) * 1.04;
    buf[i*4+2] = (rnd() - 0.5) * 0.9;
    buf[i*4+3] = 0;
  }
}
// Angle and offset come from the particle index, not rnd(), so every ring scene puts a given
// particle in the same spot and thinking -> speaking morphs in place instead of reshuffling.
function ring(i0, i1, R, thick, flag){
  const h = x => x - Math.floor(x);
  for (let i = i0; i < i1; i++){
    const a = h(i * 0.6180339887) * Math.PI * 2;
    const r = R * (1 + (h(Math.sin(i * 12.9898) * 43758.5453) + h(Math.sin(i * 78.233) * 43758.5453) - 1) * thick * 1.7);
    buf[i*4] = Math.cos(a) * r; buf[i*4+1] = Math.sin(a) * r; buf[i*4+2] = (rnd() - 0.5) * 0.01; buf[i*4+3] = flag;
  }
}
function ball(i0, i1, R, thick, flag){
  for (let i = i0; i < i1; i++){
    const x = gauss(), y = gauss(), z = gauss();
    const l = Math.hypot(x, y, z) || 1;
    const r = R * (1 + (rnd() - 0.5) * thick);
    buf[i*4] = x / l * r; buf[i*4+1] = y / l * r; buf[i*4+2] = z / l * r; buf[i*4+3] = flag;
  }
}
function shell(i0, i1, R0, R1, flag){
  for (let i = i0; i < i1; i++){
    const x = gauss(), y = gauss(), z = gauss();
    const l = Math.hypot(x, y, z) || 1;
    const r = R0 + (R1 - R0) * rnd();
    buf[i*4] = x / l * r; buf[i*4+1] = y / l * r; buf[i*4+2] = z / l * r; buf[i*4+3] = flag;
  }
}
// particles with no job this scene: the shader sends them off screen (flag 4)
function away(i0, i1){
  for (let i = i0; i < i1; i++){ buf[i*4] = buf[i*4+1] = buf[i*4+2] = 0; buf[i*4+3] = 4; }
}

// A video's particles: streaming away from its edges as fast as it's loud (flag 8, FS_UPDATE),
// off the top and bottom, and off the sides too when it has room there. Palette 7 colors each one
// from the picture at the edge it leaves (VS_POINTS).
function wisps(i0, i1, cx, cy, hw, hh, sides = false){
  const side = sides ? hh / (hw + hh) : 0;
  for (let i = i0; i < i1; i++){
    const along = rnd() * 2 - 1;
    if (rnd() < side){
      const dir = i & 1 ? 3 : 2;
      buf[i*4] = cx + (dir === 3 ? hw : -hw); buf[i*4+1] = cy + along * hh; buf[i*4+2] = dir;
    } else {
      const dir = i & 1 ? 0 : 1;
      buf[i*4] = cx + along * hw; buf[i*4+1] = cy + (dir === 0 ? hh : -hh); buf[i*4+2] = dir;
    }
    buf[i*4+3] = 8 + 16 * 7;
  }
}
// where a video widget's picture goes, in the text canvas's pixels: as big as its place allows at
// the video's shape, centered on the shelf, against its corner's edges
function videoBox(w, geo){
  const asp = (w.data && w.data.aspect) || 16 / 9, CH = 960;
  if (geo.shelf){
    const b = widgetBox(geo); let wd = b.w, h = wd / asp;
    if (h > b.h){ h = b.h; wd = h * asp; }
    return {x: b.x + (b.w - wd) / 2, y: b.y + (b.h - h) / 2, w: wd, h};
  }
  let wd = geo.width, h = wd / asp;
  if (h > CH * 0.2){ h = CH * 0.2; wd = h * asp; }
  return {x: geo.right ? geo.x - wd : geo.x, y: w.slot.startsWith('bottom') ? geo.y + 14 - h : geo.y - 14, w: wd, h};
}

// text / line-art sampling: draw white on black in a 2D canvas, then use the lit pixels as targets
function textCanvas(){
  const CH = 960, CW = Math.max(64, Math.round(CH * aspect));
  const cv = document.createElement('canvas'); cv.width = CW; cv.height = CH;
  const g = cv.getContext('2d', {willReadFrequently: true});
  g.fillStyle = '#000'; g.fillRect(0, 0, CW, CH);
  g.fillStyle = '#fff'; g.strokeStyle = '#fff';
  g.textAlign = 'center'; g.textBaseline = 'middle';
  return {g, CW, CH};
}
// ---------- type: one scale for every word on the page ----------
// Seven roles, for canvas text (crisp and particles) and, through CSS variables, the overlay.
// Text that has to fit shrinks within its own role (fitText); nothing picks a size of its own.
const FACE = '"Helvetica Neue", Helvetica, Arial, sans-serif';
const ROUNDED = '"Arial Rounded MT Bold", "Nunito", "Helvetica Neue", Arial, sans-serif';
const TYPE = {
  display: {size: 96,  weight: 300},                // the resting clock
  hero:    {size: 170, weight: 800, face: ROUNDED}, // a full scene's number: timer, clock, weather; as large as fits
  value:   {size: 40,  weight: 300},                // a widget's number
  title:   {size: 22,  weight: 600},                // a headline: widget, note, track, her caption
  body:    {size: 19,  weight: 400},                // rows and running text
  detail:  {size: 14,  weight: 500},                // secondary values, ages, hints
  caps:    {size: 13,  weight: 600, spacing: 3},    // every uppercase caption
};
// g's font for a role (with its letter spacing); `size` only when fitting (see fitText)
function type(g, role, size){
  const t = TYPE[role];
  g.font = `${t.weight} ${size || t.size}px ${t.face || FACE}`;
  if ('letterSpacing' in g) g.letterSpacing = (t.spacing || 0) + 'px';
}
// `text` in `role`, cut short with an ellipsis to fit `maxWidth`. Words keep their role's size, so
// rows read as one list; only numbers (value, hero) shrink, to four-fifths, since they can't be cut.
const SHRINKS = ['value', 'hero'];
function fitText(g, text, role, maxWidth, tabular = false){
  const measure = value => g.measureText(tabular ? value.replace(/[0-9]/g, '0') : value).width;
  let size = TYPE[role].size;
  const least = SHRINKS.includes(role) ? Math.round(size * 0.8) : size;
  type(g, role, size);
  while (size > least && measure(text) > maxWidth) type(g, role, --size);
  if (measure(text) > maxWidth){
    while (text.length && measure(text + '…') > maxWidth) text = text.slice(0, -1);
    text += '…';
  }
  return text;
}
// ---------- end type
// the overlay's CSS reads the same scale
for (const [role, t] of Object.entries(TYPE)){
  document.documentElement.style.setProperty(`--${role}`, `${t.weight} ${t.size}px ${t.face || FACE}`);
  document.documentElement.style.setProperty(`--${role}-spacing`, (t.spacing || 0) + 'px');
}
// The lit pixels of a text canvas, as x, y pairs. `r` ({x, y, w, h}) limits it to where the caller
// drew: reading back and scanning the whole 540x960 canvas cost a few ms each time, and a widget's
// redraw harvests once per mark or gauge (the health gauges took 25 ms a redraw, dropping frames).
function harvest(tc, r){
  const x0 = r ? Math.max(0, Math.floor(r.x)) : 0, y0 = r ? Math.max(0, Math.floor(r.y)) : 0;
  const x1 = r ? Math.min(tc.CW, Math.ceil(r.x + r.w)) : tc.CW, y1 = r ? Math.min(tc.CH, Math.ceil(r.y + r.h)) : tc.CH;
  const w = x1 - x0, h = y1 - y0, pts = [];
  if (w <= 0 || h <= 0) return pts;
  // a pixel as one little-endian word: its red channel is the low byte
  const d = new Uint32Array(tc.g.getImageData(x0, y0, w, h).data.buffer);
  for (let y = 0, k = 0; y < h; y++) for (let x = 0; x < w; x++, k++) if ((d[k] & 0xff) > 110) pts.push(x0 + x, y0 + y);
  return pts;
}
// a box grown by `pad` on every side, for harvest
const padded = (b, pad = 24) => ({x: b.x - pad, y: b.y - pad, w: b.w + pad * 2, h: b.h + pad * 2});
function fillFrom(i0, i1, pts, tc, jit){
  const n = pts.length / 2;
  if (!n) return;
  for (let i = i0; i < i1; i++){
    const k = ((rnd() * n) | 0) * 2;
    const px = pts[k] + rnd() - 0.5, py = pts[k+1] + rnd() - 0.5;
    buf[i*4]   = (px / tc.CW - 0.5) * 2 * aspect + (rnd() - 0.5) * jit;
    buf[i*4+1] = -(py / tc.CH - 0.5) * 2 + (rnd() - 0.5) * jit;
    buf[i*4+2] = (rnd() - 0.5) * 0.01;
    buf[i*4+3] = 0;
  }
}

function clockStrings(){
  const d = new Date();
  const h = d.getHours() % 12 || 12;
  const mm = String(d.getMinutes()).padStart(2, '0');
  return {
    hh: String(h).padStart(2, '0'), mm,
    small: `${h}:${mm}`,
    date: d.toLocaleDateString('en-US', {weekday:'long', month:'long', day:'numeric'}).toUpperCase(),
    shortDate: d.toLocaleDateString('en-US', {weekday:'short', month:'short', day:'numeric'}).toUpperCase()
  };
}
function cornerClock(tc){
  const s = clockStrings(), g = tc.g;
  g.textAlign = 'left';
  type(g, 'title'); g.fillText(s.small, 26, 40);
  type(g, 'caps'); g.fillText(s.shortDate, 26, 62);
  g.textAlign = 'center';
}
let feedRect = [0, -0.04, 0.8, 0.32];
// Every example and whether to show the occasional tip (glassd's {t:'abilities'}).
let abilities = {wake: 'mirror', tips: false, examples: []};
// latest weather from glassd (placeholder until the first report)
let weatherNow = {temp: 55, label: 'overcast', icon: 'cloud', hi: 61, lo: 40, rain: 0, when: 'now'};
// running timers from glassd: [{label, ends_ms (wall clock), total_ms}]; timerDone = label that just finished
let timersLive = [], timerDone = null;
let externalWidgets = [];
let widgetPreferences = {};
let notesLive = [];   // glassd's inbox, most important first
let agendaLive = [];  // glassd's calendar days ahead ({title, start_ms, end_ms, all_day, day, weekday?})
let networkLive = []; // what's wrong with the network, from glassd net.rs ({title, detail, level}); [] = fine
// Canvas pixels (text-canvas space) to simulation space, matching fillFrom().
function toSim(px, py, CW, CH){ return [(px / CW - 0.5) * 2 * aspect, -(py / CH - 0.5) * 2]; }

// Each agent's own icon, in particles in its color: Claude a sparkle, Codex code, Hermes a bolt,
// any other agent a robot. Errors keep the alert triangle; no agent (a readout row), the mark.
const AGENT_ICONS = {claude:'stars', pixelforge:'stars', promptforge:'stars', codex:'code-slash', hermes:'lightning-charge'};
function agentIcon(source){
  const a = String(source || '').toLowerCase().split(/[\s\u00b7]+/)[0];
  if (!a || a === 'mirror') return null;
  const icon = AGENT_ICONS[a] || 'robot';
  return hasIcon(icon) ? icon : null;
}
function drawAgentGlyph(g, source, state, x, y, r){
  const icon = state === 'error' ? null : agentIcon(source);
  if (!icon) return drawAgentMark(g, state, x, y, r);
  // working agents full size; idle ones smaller, beside their dimmed words
  g.save(); g.fillStyle = '#fff'; drawIcon(g, icon, x, y, r * (state === 'idle' ? 2.1 : 2.8)); g.restore();
}
function drawAgentMark(g, state, x, y, r){
  g.save(); g.fillStyle = '#fff'; g.strokeStyle = '#fff'; g.lineWidth = r * 0.35;
  if (state === 'error'){
    g.beginPath(); g.moveTo(x, y - r * 1.1); g.lineTo(x + r * 1.05, y + r * 0.8); g.lineTo(x - r * 1.05, y + r * 0.8); g.closePath(); g.fill();
    g.fillStyle = '#000'; g.fillRect(x - r * 0.13, y - r * 0.45, r * 0.26, r * 0.7); g.fillRect(x - r * 0.13, y + r * 0.38, r * 0.26, r * 0.22);
  } else if (state === 'running'){ g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fill(); }
  else { g.beginPath(); g.arc(x, y, r * 0.85, 0, Math.PI * 2); g.stroke(); }
  g.restore();
}
function nextTimer(){
  const now = Date.now();
  return timersLive.filter(t => t.ends_ms > now).sort((a, b) => a.ends_ms - b.ends_ms)[0] || null;
}
function timerFrac(){
  const t = nextTimer();
  return t ? Math.max(0, (t.ends_ms - Date.now()) / t.total_ms) : (timerDone ? 1 : 0);
}
function fmtLeft(ms){
  const s = Math.max(0, Math.ceil(ms / 1000)), d = Math.floor(s / 86400), h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, sec = s % 60;
  const p2 = n => String(n).padStart(2, '0');
  if (d) return h % 24 ? `${d}d ${h % 24}h` : `${d}d`;     // a day or more: days and hours
  return h ? `${h}:${p2(m)}:${p2(sec)}` : `${m}:${p2(sec)}`;
}
// Timer scene, flip-clock style: each character of the countdown owns a fixed range of
// particles, so a tick only re-targets the characters that changed (usually just the last
// digit) instead of sending every particle somewhere new each second.
let timerLayout = null;
function layoutTimer(full){
  const t = nextTimer();
  const text = t ? fmtLeft(t.ends_ms - Date.now()) : (timerDone ? 'Done!' : '0:00');
  const label = t ? t.label : (timerDone || '');
  const pattern = text.replace(/[0-9]/g, '9');
  if (!full && (!timerLayout || timerLayout.pattern !== pattern || timerLayout.label !== label)) return false;
  if (!full && timerLayout.text === text) return true;
  const chars = [...text], size = text.length > 5 ? 64 : 84, y = 0.5;
  if (full){
    const digit = c => /[0-9]/.test(c);
    const weights = chars.map(c => c === ':' ? 0.3 : 1);
    const textN = Math.floor(SCENE_END * 0.30), sum = weights.reduce((a, b) => a + b, 0);
    let at = 0;
    const ranges = weights.map(w => { const n = Math.floor(textN * w / sum); const r = [at, at + n]; at += n; return r; });
    // digits all get the width of "0" so the layout doesn't jiggle as they change
    const m = textCanvas().g; type(m, 'hero', size);
    const widths = chars.map(c => m.measureText(digit(c) ? '0' : c).width);
    const cw = textCanvas().CW;
    let x = cw / 2 - widths.reduce((a, b) => a + b, 0) / 2;
    const xs = widths.map(w => { const c = x + w / 2; x += w; return c; });
    timerLayout = {pattern, label, text: null, chars: [], ranges, xs, size};
    const labelN = label && label !== 'timer' ? Math.floor(SCENE_END * 0.04) : 0;
    if (labelN){
      const tc = textCanvas(); type(tc.g, 'caps'); tc.g.fillText(label.toUpperCase(), tc.CW / 2, tc.CH * y + 58);
      fillFrom(textN, textN + labelN, harvest(tc), tc, 0.0015);
    }
    const ringN = Math.floor(SCENE_END * 0.25);
    ring(textN + labelN, textN + labelN + ringN, 0.36, 0.02, 7);
    away(textN + labelN + ringN, SCENE_END);
  }
  const L = timerLayout;
  chars.forEach((c, k) => {
    if (L.chars[k] === c) return;
    const tc = textCanvas(); type(tc.g, 'hero', L.size); tc.g.fillText(c, L.xs[k], tc.CH * y);
    fillFrom(L.ranges[k][0], L.ranges[k][1], harvest(tc), tc, 0.0015);
  });
  L.text = text; L.chars = chars;
  return true;
}
