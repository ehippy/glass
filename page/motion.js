'use strict';
// Scene sequencing and physics, glitches, the ink, effects, keys and taps.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- scene sequencing and per-scene physics ----------
// listen -> think -> (snap) answer, the way a real request would flow
const SEQ = ['idle', 'listen', 'think', 'clock', 'listen', 'think', 'weather', 'ambient'];
const DUR = {ghost: 22, idle: 5.5, listen: 2.8, think: 2.8, speak: 4.0, clock: 5.5, video: 6.5, ambient: 6.0, off: 4.0,
             weather: 8.0, timer: 6.0};
// scenes that show the time and need rebuilding when the minute changes
const CLOCKED = new Set(['idle', 'clock', 'ambient']);
const SNAP_TIME = 0.5;
const PHYS = {
  ghost: {rot:0, spring:44, damp:10, turb:0.003, jit:0.001, burst:1.6},
  idle:   {rot: 0.22, spring: 14, damp: 5.0, turb: 0.12, jit: 0.014, burst: 3.0},
  listen: {rot: 0.70, spring: 18, damp: 5.5, turb: 0.20, jit: 0.020, burst: 2.5},
  think:  {rot: 0.00, spring: 16, damp: 5.0, turb: 0.06, jit: 0.004, burst: 2.5, bright: 0.6},
  speak:  {rot: 0.00, spring: 18, damp: 5.5, turb: 0.10, jit: 0.010, burst: 2.5, bright: 0.9},
  ambient:{rot: 0.00, spring: 9,  damp: 5.0, turb: 0.04, jit: 0.002, burst: 1.2, bright: 0.6},
  off:    {rot: 0.00, spring: 3,  damp: 2.2, turb: 0.25, jit: 0.010, burst: 0.4, bright: 0},
  clock:  {rot: 0.00, spring: 15, damp: 6.0, turb: 0.05, jit: 0.003, burst: 3.5},
  now_playing:{rot:0,spring:9,damp:5,turb:0.02,jit:0.002,burst:0.5,bright:0.6},
  // a widget he put in the center: the scene's swarm draws it, and her ring docks small at the bottom
  center_widget:{rot:0,spring:12,damp:5.5,turb:0.02,jit:0.002,burst:1,bright:0.8},
  widget_catalog:{rot:0,spring:15,damp:6,turb:0.03,jit:0.002,burst:1,bright:0.8},
  widget_layout:{rot:0,spring:15,damp:6,turb:0.03,jit:0.002,burst:1,bright:0.8},
  weather_week:{rot:0,spring:15,damp:6,turb:0.03,jit:0.002,burst:1,bright:0.8},
  wiki:{rot:0,spring:15,damp:6,turb:0.03,jit:0.002,burst:1,bright:0.8},
  picture:{rot:0,spring:15,damp:6,turb:0.03,jit:0.002,burst:1,bright:0.8},
  notes:  {rot: 0.00, spring: 15, damp: 6.0, turb: 0.05, jit: 0.003, burst: 3.5, bright: 0.75},
  widget: {rot: 0.00, spring: 15, damp: 6.0, turb: 0.04, jit: 0.002, burst: 3.0, bright: 0.85},
  weather:{rot: 0.00, spring: 15, damp: 6.0, turb: 0.05, jit: 0.003, burst: 3.5},
  timer:  {rot: 0.00, spring: 15, damp: 6.0, turb: 0.04, jit: 0.002, burst: 2.5},
  video:  {rot: 0.00, spring: 9, damp: 4.0, turb: 0.12, jit: 0.004, burst: 2.0}
};
let si = 0, cur = SEQ[0], sceneT = 0, transT = 0, snapT = 0, blast = 0;

function uploadScene(keepTimers){
  const data = build(cur);
  gl.bindTexture(gl.TEXTURE_2D, targetTex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, TEX, TEX, 0, gl.RGBA, gl.FLOAT, data);
  if (!keepTimers){ sceneT = 0; transT = 0; }
}
function goIdx(i){
  si = ((i % SEQ.length) + SEQ.length) % SEQ.length;
  try { sessionStorage.setItem('mirror.scene', si); } catch (e) {}
  if (live && live.on) stage.show({scene:SEQ[si]},performance.now());
  setScene(SEQ[si]);
}
function setScene(name){
  if (!PHYS[name]) return;
  const prev = cur;
  cur = name; uploadScene(false);
  // an answer arriving out of "think" collapses to a point and bursts into the new scene
  // (not into speaking: the thinking ring just becomes the voice ring)
  snapT = (prev === 'think' && !['listen', 'think', 'speak'].includes(cur)) ? SNAP_TIME : 0;
  // ring to ring is a morph, not a scene change: skip the scatter-and-reform, just slide over
  if ((prev === 'think' && cur === 'speak') || (prev === 'speak' && cur === 'think')) transT = 2.5;
  if (!snapT && GLITCH && rnd() < 0.6) glitch('quiver');
  renderSlotMap(); renderCatalog(); renderWeek(); renderWiki(); renderPicture(); if (cur !== 'notes') renderNotes(); if (cur !== 'widget') renderBig();
}

// ---------- glitches ----------
// Short, rare disturbances layered on top of the sim: a fuzzy shiver,
// a round pop the springs recover from, a flicker.
const G = {quivT: 0, quivA: 0, flickT: 0, next: 2 + rnd() * 3,
           shake: [0, 0], kick: [0, 0, 0, 0], flick: 1, pending: null, quivDir: [1, 0]};
// a deliberate one-frame push at (x, y): radius, strength (negative pulls inward)
function kick(x, y, r, strength){ G.pending = [x, y, r, strength]; }
// A picture asked for full screen is shown as it is: no shiver, pop or flicker over it.
const calmScene = () => cur === 'picture' || cur === 'ghost';
function glitch(kind){
  if (calmScene()) return;
  if (!kind){
    const r = rnd();
    kind = r < 0.45 ? 'quiver' : r < 0.85 ? 'pop' : 'flick';
  }
  if (kind === 'quiver'){ G.quivT = 0.08 + rnd() * 0.22; G.quivA = (0.003 + rnd() * 0.006) * GLITCH; }
  else if (kind === 'pop'){ G.kick = [(rnd() * 2 - 1) * aspect * 0.7, rnd() * 1.4 - 0.7, 0.06 + rnd() * 0.12, (0.5 + rnd() * 0.8) * GLITCH]; }
  else if (kind === 'flick'){ G.flickT = 0.04 + rnd() * 0.12; }
}
function glitchStep(dt){
  G.kick[3] = 0; G.flick = 1; G.shake[0] = G.shake[1] = 0;
  if (G.pending){ G.kick = G.pending; G.pending = null; }
  if (!GLITCH) return;
  if (calmScene()){ G.quivT = G.flickT = 0; return; }
  if ((G.next -= dt) <= 0){
    glitch();
    if (rnd() < 0.2) glitch();                       // sometimes two at once
    G.next = (1.5 + rnd() * 5) / Math.sqrt(GLITCH);
  }
  if (G.quivT > 0){
    G.quivT -= dt;
    G.shake = [(rnd() - 0.5) * G.quivA * 2, (rnd() - 0.5) * G.quivA];
    const qa = rnd() * 6.2831853;
    G.quivDir = [Math.cos(qa), Math.sin(qa)];      // which way the crisp words split off register
  }
  if (G.flickT > 0){ G.flickT -= dt; G.flick = rnd() < 0.5 ? 0.45 : 1.25; }
}
// ---------- the crisp ink's own share of all that ----------
// How much of the readable word is on screen: none while its swarm is genuinely in flight — the
// collapse into a knot, the blast that ends it, the dust a restart throws everything into, a widget
// arriving or moving slots with a new word to carry. Everything short of that, the ink follows
// instead of hiding: see inkStep's `wander`, which is the scene's burst turbulence, and is why a
// word stays legible while its particles drift.
const INK = {a: 1, kick: 0, wander: 0, fly: 0};
function inkStep(dt, ph){
  // a word that has just arrived or changed slots is being carried there by the swarm: hold off
  for (const s of widgetState.slots.values()) if (s.carried){ s.carried = false; INK.fly = Math.max(INK.fly, 0.22); }
  if (G.kick[3] !== 0) INK.kick = 1;
  INK.kick *= Math.exp(-ph.damp * dt);
  if (snapT > 0 || blast > 0) INK.fly = 0.5;        // in flight: hold the words off a moment more
  else INK.fly = Math.max(0, INK.fly - dt);
  INK.a += ((INK.fly > 0 ? 0 : 1) - INK.a) * Math.min(1, dt * (INK.fly > 0 ? 16 : 3.2));
  // while a scene is converging, `settle` in the sim keeps every spring slack and puts the whole
  // pool in the burst field, words' particles included: how far that carries a particle before its
  // damping and returning spring fetch it back, easing off as the scene converges (all of them
  // within about 1.4 s of a scene change)
  INK.wander = ph.burst / ph.damp * 0.25 * Math.max(0, 1 - Math.min(1, (transT - 0.1) / 1.3));
}
// what the swarm draws its widgets and their words at: the scene's own brightness, with the floor
// they keep so the shelf stays readable while she rests dim (see uWidgetFloor, uBright). The crisp
// words dim and rise with that, instead of holding full white over a swarm that has.
const inkBright = () => cur === 'off' ? 0 : Math.max(brightNow * night, 0.95 * (0.6 + 0.4 * night));
const next = () => goIdx(si + 1);

// ---------- effects: particles that show what just happened ----------
// The effects pool (FX_START.., two channels) is placed and aimed directly from here, outside the
// scenes: a message flying to an agent and landing or falling back, a reply streaming in, your
// words going into her, a note arriving from its sender or swept away as dust, the timer's bell,
// a shrug when what she heard wasn't for her. Each effect is a function of time on one channel.
const FX_HALF = FX_N / 2;
const fx = [0, 1].map(() => ({e: null, alpha: 0, spring: 9, damp: 4.2, agent: null, outcome: null}));
let wobble = 0, thinkOpen = 0, thinkPhase = 0, collapse = 0, lift = 0;
// While she talks over a shelf in use, she rises above it (about a tenth of the screen) and
// settles back when it empties, instead of the shelf moving out of her way.
function stepLift(dt){
  const shelf = [...widgetState.slots].some(([slot, e]) => slot.startsWith('shelf') && e.id);
  const want = shelf && GlassWidgets.SHELF_SCENES.includes(cur) ? 0.2 : 0;
  lift += (want - lift) * Math.min(1, dt * 3);
}
const hashStr = str => { let h = 2166136261; for (const ch of str) h = Math.imul(h ^ ch.charCodeAt(0), 16777619); return (h >>> 0) / 4294967296; };
// where she is: the center, or the small dock at the bottom while a scene is full screen
function herPoint(){ return cur === 'ghost' ? [0,-0.21] : stage.dock && cur !== 'off' ? [0, -0.78] : [0, 0]; }
// where an agent is: a fixed direction per name, at the edge of the screen
function edgePoint(name){
  const a = hashStr(String(name).toLowerCase()) * Math.PI * 2, dx = Math.cos(a), dy = Math.sin(a);
  const k = Math.min(aspect * 0.9 / Math.max(Math.abs(dx), 1e-3), 0.9 / Math.max(Math.abs(dy), 1e-3));
  return [dx * k, dy * k];
}
function fxRows(c){ return [FX_START + c * FX_HALF, FX_START + (c + 1) * FX_HALF]; }
// aims channel c: fn(k, n) -> [x, y, z, flag]; color is a palette index
function fxAim(c, fn, color = PAL.white){
  const [i0, i1] = fxRows(c), n = i1 - i0;
  for (let k = 0; k < n; k++){
    const [x, y, z, flag] = fn(k, n), i = (i0 + k) * 4;
    buf[i] = x; buf[i+1] = y; buf[i+2] = z || 0; buf[i+3] = (flag ?? 6) + 16 * color;
  }
  gl.bindTexture(gl.TEXTURE_2D, targetTex);
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i0 / TEX, TEX, n / TEX, gl.RGBA, gl.FLOAT, buf.subarray(i0 * 4, i1 * 4));
}
// puts channel c's particles somewhere, at rest: fn(k, n) -> [x, y]
function fxPlace(c, fn){
  const [i0, i1] = fxRows(c), n = i1 - i0, pos = new Float32Array(n * 4), vel = new Float32Array(n * 4);
  for (let k = 0; k < n; k++){ const [x, y] = fn(k, n); pos[k*4] = x; pos[k*4+1] = y; pos[k*4+2] = (rnd() - 0.5) * 0.02; }
  for (const st of sim){
    gl.bindTexture(gl.TEXTURE_2D, st.pos); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i0 / TEX, TEX, n / TEX, gl.RGBA, gl.FLOAT, pos);
    gl.bindTexture(gl.TEXTURE_2D, st.vel); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i0 / TEX, TEX, n / TEX, gl.RGBA, gl.FLOAT, vel);
  }
}
const cloud = ([x, y], r) => () => [x + gauss() * r, y + gauss() * r];
const cloudAt = ([x, y], r) => () => [x + gauss() * r, y + gauss() * r, 0, 6];
function fxIdle(c){ fx[c].e = null; fx[c].alpha = 0; fxAim(c, () => [0, 0, 0, 4]); }
// runs an effect on channel c: step(t, s) every frame, false when it's done; s is its scratch state
function fxRun(c, step, spring = 9, damp = 4.2){ Object.assign(fx[c], {e: {t: 0, step, s: {}}, alpha: 1, spring, damp}); }
function fxStep(dt){
  for (let c = 0; c < 2; c++){
    const e = fx[c].e;
    if (e && e.step(e.t += dt, e.s) === false) fxIdle(c);
  }
  wobble *= Math.exp(-dt / 0.7);
  collapse *= Math.exp(-dt / 0.22);
  thinkOpen *= Math.exp(-dt / 0.6);
  thinkPhase += dt * (2.6 + 9 * thinkOpen);
}
const once = (s, key, t, when) => (t >= when && !s[key]) ? (s[key] = true) : false;
// fades channel c out over [from, from + len]; false once it's gone
const fade = (c, t, from, len) => { if (t > from) fx[c].alpha = Math.max(0, 1 - (t - from) / len); return t < from + len; };
function glyphs(tc){
  const pts = harvest(tc);
  return pts.length ? () => { const k = ((rnd() * pts.length / 2) | 0) * 2; return toSim(pts[k], pts[k+1], tc.CW, tc.CH); } : null;
}

// A message on its way: a knot of her particles flies to the agent's side. It lands with a flash
// when they acknowledge it, drifts on when unconfirmed, and falls back to her when they're away.
function fxSend(agent){
  const to = edgePoint(agent), color = agentColor(agent, 'running');
  fxPlace(1, cloud(herPoint(), 0.02));
  fxAim(1, cloudAt([to[0] * 0.88, to[1] * 0.88], 0.03), color);
  Object.assign(fx[1], {agent, outcome: null});
  fxRun(1, (t, s) => {
    const o = fx[1].outcome;
    if (!o) return t < 12 || fade(1, t, 12, 1);
    s.at ??= Math.max(t, 1.0);                       // let it arrive before it reacts
    const u = t - s.at;
    if (u < 0) return true;
    if (o === 'delivered'){
      if (once(s, 'land', u, 0)){ kick(to[0], to[1], 0.35, 1.4); fxAim(1, cloudAt([to[0] * 1.7, to[1] * 1.7], 0.05), color); }
      return fade(1, u, 0.25, 0.6);
    }
    if (o === 'sent'){
      if (once(s, 'drift', u, 0)) fxAim(1, () => [to[0] * 0.06 + gauss() * 0.01, to[1] * 0.06 + gauss() * 0.01, 0, 15], color);
      return fade(1, u, 0.4, 2.2);
    }
    if (once(s, 'back', u, 0)) fxAim(1, cloudAt(herPoint(), 0.12), color);
    return fade(1, u, 0.9, 1.0);
  });
}
// An agent's reply streaming in from their side and gathering into her ring as she reads it.
function fxReply(agent){
  const to = herPoint(), color = agentColor(agent, 'running'), R = stage.dock ? 0.065 : 0.27;
  fxPlace(1, cloud(edgePoint(agent), 0.07));
  fxAim(1, cloudAt(to, 0.03), color);
  fx[1].agent = null;
  fxRun(1, (t, s) => {
    if (once(s, 'ring', t, 0.9)) fxAim(1, () => { const a = rnd() * Math.PI * 2; return [to[0] + Math.cos(a) * R, to[1] + Math.sin(a) * R, 0, 6]; }, color);
    return fade(1, t, 1.4, 0.8);
  });
}
// What you said, briefly in particles where the captions sit, then drawn into her.
function fxWords(text){
  text = String(text || '').trim();
  if (!text || cur === 'off') return;
  const tc = textCanvas(), g = tc.g, lines = [];
  type(g, 'title');
  for (const word of text.split(/\s+/)){
    const tail = lines.length ? lines[lines.length - 1] + ' ' + word : word;
    if (lines.length && g.measureText(tail).width <= tc.CW * 0.85) lines[lines.length - 1] = tail;
    else if (lines.length < 2) lines.push(word);
  }
  lines.forEach((l, k) => g.fillText(l, tc.CW / 2, tc.CH * 0.66 + k * 44));
  const glyph = glyphs(tc);
  if (!glyph) return;
  const spots = [];
  fxPlace(0, k => (spots[k] = glyph()));
  fxAim(0, k => [spots[k][0], spots[k][1], 0, 6]);
  fxRun(0, (t, s) => {
    if (once(s, 'in', t, 0.5)) fxAim(0, cloudAt(herPoint(), 0.05));
    return fade(0, t, 1.1, 0.6);
  });
}
// A note arriving: a stream from the sender's side into the note; an urgent one lands with a shockwave.
function fxNoteArrives(note, lines){
  if (!lines || !lines.length) return;
  const tc = textCanvas(), [x, y] = toSim(lines[0].x, lines[0].y, tc.CW, tc.CH);
  const color = agentColor(note.from || '', note.level === 'urgent' ? 'error' : 'running');
  fxPlace(0, cloud(edgePoint(note.from || ''), 0.05));
  fxAim(0, () => [x + rnd() * 0.6, y + gauss() * 0.015, 0, 6], color);
  fxRun(0, (t, s) => {
    if (note.level === 'urgent' && once(s, 'shock', t, 0.9)) kick(x + 0.3, y, 2.6, 1.2);
    return fade(0, t, 1.0, 0.5);
  });
}
// A dismissed note: its words left in particles where they were, blown away like dust.
function fxSweep(lines){
  const tc = textCanvas(), g = tc.g;
  g.textAlign = 'left'; type(g, 'title');
  lines.forEach(l => g.fillText(l.text, l.x, l.y));
  const glyph = glyphs(tc);
  if (!glyph) return;
  fxPlace(0, glyph);
  fxAim(0, () => [0.32 + gauss() * 0.06, -0.06 + gauss() * 0.04, 0, 15]);
  fxRun(0, t => fade(0, t, 0.3, 1.5));
}
// The timer's bell: once "Done!" has formed, a ring bursts out from it just outside the timer's
// own ring and rings, its shape wobbling as the ringing dies away.
function fxBell(){
  const WAIT = 1.3;
  fxRun(1, (t, s) => {
    if (t < WAIT) return true;
    if (once(s, 'burst', t, WAIT)){ fxPlace(1, () => [(rnd() - 0.5) * 0.4, (rnd() - 0.5) * 0.15]); fx[1].alpha = 1; }
    const u = t - WAIT, R = 0.42, A = 0.12 * Math.exp(-u / 0.8) * Math.sin(u * 10);
    fxAim(1, (k, n) => { const a = k / n * Math.PI * 2, r = R * (1 + A * Math.cos(2 * a)); return [Math.cos(a) * r, Math.sin(a) * r, 0, 6]; });
    return fade(1, u, 2.2, 0.8);
  }, 120, 12);
  fx[1].alpha = 0;     // nothing to see until it bursts
}
// Heard, but not for her: the ring she was thinking with lifts off and drifts up, letting it go.
function fxShrug(){
  const [x, y] = herPoint(), R = stage.dock ? 0.065 : 0.27;
  fxPlace(0, () => { const a = rnd() * Math.PI * 2; return [x + Math.cos(a) * R, y + Math.sin(a) * R]; });
  fxAim(0, () => [gauss() * 0.02, 0.22 + rnd() * 0.08, 0, 15]);
  fxRun(0, t => fade(0, t, 0.2, 1.3));
}
// glassd (re)started: every particle scatters to dust and assembles into her again
function scatterAll(){
  const pos = new Float32Array(N * 4), vel = new Float32Array(N * 4);
  for (let i = 0; i < N; i++){ pos[i*4] = (rnd() * 2 - 1) * aspect; pos[i*4+1] = rnd() * 2 - 1; pos[i*4+2] = (rnd() - 0.5) * 0.6; }
  for (const st of sim){
    gl.bindTexture(gl.TEXTURE_2D, st.pos); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, TEX, TEX, gl.RGBA, gl.FLOAT, pos);
    gl.bindTexture(gl.TEXTURE_2D, st.vel); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, TEX, TEX, gl.RGBA, gl.FLOAT, vel);
  }
  transT = 0;
  INK.fly = 0.5;      // the crisp words wait for the swarm to come back together
}
fxIdle(0); fxIdle(1);

addEventListener('keydown', e => {
  if (catalogPanel.contains(e.target)) return;
  if (e.code === 'Space' || e.key === 'ArrowRight'){ next(); e.preventDefault(); }
  else if (e.key === 'ArrowLeft') goIdx(si - 1);
  else if (e.key === '9'){
    if (live.on) stage.show({scene:'ghost'},performance.now());
    setScene('ghost');
  }
  else if (e.key === 'a') auto = !auto;
  else if (e.key === 'g') glitch();
  else if (/^[0-9]$/.test(e.key)) goIdx((+e.key + 9) % 10);
});
addEventListener('pointerdown', event => { if (!catalogPanel.contains(event.target)) next(); });
addEventListener('resize', () => { clearTimeout(resize.t); resize.t = setTimeout(resize, 120); });
