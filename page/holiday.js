'use strict';
// Holiday looks: a slice of the swarm (HOLI_START.., shapes.js) dressed up for the season. glassd's
// holiday plugin says which look is up ({"t":"holiday","look":...}, null for none); each look lays
// its particles out once and the shaders bring them to life (FS_UPDATE: flag 9 snowflakes fall and
// turn; VS_POINTS: the lights twinkle). Colors 8-15 of the palette are the look's own.
// The looks that move (holiday-looks.js) instead place every particle themselves each frame.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

let holidayLook = null;                 // the look that's up, by name
let holiBulbs = [0, 0, 1];              // the twinkling lights: first particle, end, particles per bulb
let holiOn = 0;                         // how far the look is faded in (frame.js)

// A look: fills [i0, i1) with its targets (unused ones away) and returns its palette (8 colors for
// slots 8-15) and where its lights are.
const HOLIDAY_LOOKS = {christmas: christmasLook};

function holidaySet(look, name){
  const moving = HOLIDAY_MOVING[look], key = look + '/' + (name || '');
  if (moving && holiMove && holiMove.key === key) return;   // told again (a reconnect): carry on
  holiMove = null; holidayCenter(false);
  if (moving){
    holidayLook = look;
    holiBulbs = [0, 0, 1];
    holiMove = {...moving({name}), key, t: 0, seen: 0, scene: cur, state: null};
    PALETTE_FLAT.set(holiMove.palette.flat(), 24);
    holiOn = 0;               // in place from its first frame, so it fades in rather than flying in
    return;
  }
  const fn = HOLIDAY_LOOKS[look];
  holidayLook = fn ? look : null;
  const i0 = HOLI_START, i1 = HOLI_START + HOLI_N;
  if (fn){
    const out = fn(i0, i1);
    PALETTE_FLAT.set(out.palette.flat(), 24);
    holiBulbs = out.bulbs;
  } else {
    away(i0, i1);
    holiBulbs = [0, 0, 1];
  }
  gl.bindTexture(gl.TEXTURE_2D, targetTex);
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i0 / TEX, TEX, HOLI_N / TEX, gl.RGBA, gl.FLOAT, buf.subarray(i0 * 4, i1 * 4));
}

// ---------- looks that move ----------
// name -> ({name}) => {palette, step(s)}: holiday-looks.js fills it. step() draws one frame with
// dot(); s is {t, dt: seconds, since: seconds since someone walked up, free: at rest, with no
// music or video in the middle of the glass, mid: 0..1, faded in while the middle is the clock's,
// hers or the look's own}. It returns true while it wants the middle to itself: the resting clock, or
// the widget put there, steps aside until it's done.
const HOLIDAY_MOVING = {};
const HER_SCENES = ['listen', 'think', 'speak'];
let holiMove = null, holiNext = 0, holiMid = 0;
let holiCenter = false;                 // a look has the middle (build() in scenes.js, activeWidgets() in widgets.js)
function holidayCenter(on){
  if (holiCenter === on) return;
  holiCenter = on;
  if (cur === 'ambient') uploadScene(true);
}
// the next particle: where, how bright (1 is the swarm's own, 4 a Christmas bulb's), which color 0-7
function dot(x, y, bright, color){
  if (holiNext >= HOLI_N || bright <= 0) return;
  const i = (HOLI_START + holiNext++) * 4;
  buf[i] = x; buf[i+1] = y; buf[i+2] = bright * 1.5; buf[i+3] = 1 + 16 * (8 + color);
}
function holidayStep(dt){
  const m = holiMove;
  if (!m) return;
  // walking up wakes the glass; speaking to her counts too, but not every sentence
  const state = HER_SCENES.includes(live.state);
  if ((m.scene === 'off' && cur !== 'off') || (state && !m.state && m.t - m.seen > 60)) m.seen = m.t;
  m.scene = cur; m.state = state;
  if (cur === 'off' && holiOn < 0.003) return;
  m.t += dt;
  const empty = cur === 'ambient' || (cur === 'now_playing' && !nowPlaying());
  const free = empty || (cur === 'center_widget' && !state && !(window.glassVideo && glassVideo.active()));
  holiMid += ((empty || holiCenter || HER_SCENES.includes(cur) ? 1 : 0) - holiMid) * Math.min(1, dt * 3);
  holiNext = 0;
  const center = m.step({t: m.t, dt, since: m.t - m.seen, free, mid: holiMid});
  holidayCenter(!!center && free);
  for (let i = HOLI_START + holiNext; i < HOLI_START + HOLI_N; i++){ buf[i*4] = buf[i*4+1] = buf[i*4+2] = 0; buf[i*4+3] = 1; }
  gl.bindTexture(gl.TEXTURE_2D, targetTex);
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, HOLI_START / TEX, TEX, HOLI_N / TEX, gl.RGBA, gl.FLOAT, buf.subarray(HOLI_START * 4, (HOLI_START + HOLI_N) * 4));
}

// nothing up until glassd says so
away(HOLI_START, HOLI_START + HOLI_N);

// ---------- Christmas ----------
// A string of big old-fashioned bulbs draped in swags across the top of the glass, a gold star
// at the middle and holly where it hangs, and a few snowflakes drifting down.
const XMAS = {red: 8, green: 9, blue: 10, orange: 11, gold: 12, wire: 13, snow: 14, leaf: 15};
function christmasLook(i0, i1){
  const palette = [
    [1.0, 0.10, 0.07],    // red
    [0.10, 1.0, 0.22],    // green
    [0.18, 0.38, 1.0],    // blue
    [1.0, 0.42, 0.04],    // orange
    [1.0, 0.78, 0.22],    // gold
    [0.16, 0.34, 0.16],   // the wire, dark green
    [0.78, 0.90, 1.0],    // snow
    [0.12, 0.62, 0.20]    // holly leaves
  ];
  const put = (i, x, y, z, flag, color) => { buf[i*4] = x; buf[i*4+1] = y; buf[i*4+2] = z; buf[i*4+3] = flag + 16 * color; };
  const A = aspect, TOP = 0.985, SAG = 0.06, SWAGS = 2 * Math.max(2, Math.round(A * 1.8));   // even: a hang point in the middle, for the star
  const x0 = -A * 1.02, x1 = A * 1.02, w = (x1 - x0) / SWAGS;
  // the string: each swag a gentle droop between hang points
  const wireY = x => { const u = ((x - x0) / w) % 1; return TOP - SAG * 4 * u * (1 - u); };
  const wireSlope = x => { const u = ((x - x0) / w) % 1; return -SAG * 4 * (1 - 2 * u) / w; };
  let i = i0;

  // the lights first (VS_POINTS twinkles this run), evenly along the string, bulbs hanging below it
  // five to a swag, clear of the holly where it hangs
  const PER = 60, EACH = 5, NB = SWAGS * EACH, colors = [XMAS.red, XMAS.green, XMAS.blue, XMAS.orange, XMAS.gold];
  const bulbStart = i;
  for (let b = 0; b < NB; b++){
    const u = 0.14 + 0.72 * (b % EACH) / (EACH - 1);
    const x = x0 + (Math.floor(b / EACH) + u) * w, y = wireY(x), tilt = Math.atan(wireSlope(x)) * 0.6;
    const col = colors[b % colors.length];
    for (let k = 0; k < PER; k++){
      // a C9 bulb: a little socket, then a teardrop hanging point-down
      let lx, ly;
      if (k < 8){ lx = ((k % 4) - 1.5) * 0.0028; ly = -0.004 - Math.floor(k / 4) * 0.003; }
      else {
        const u = rnd(), a = rnd() * Math.PI * 2, r = Math.sqrt(rnd());
        const half = 0.0165 * (1 - 0.55 * u) * (0.35 + 0.65 * Math.sin(Math.PI * Math.min(1, u * 1.15 + 0.1)));
        lx = Math.cos(a) * r * half; ly = -0.011 - u * 0.034 + Math.sin(a) * r * 0.003;
      }
      const c = Math.cos(tilt), s = Math.sin(tilt);
      put(i++, x + c * lx - s * ly, y + s * lx + c * ly, 0.01, 0, k < 8 ? XMAS.wire : col);
    }
  }
  const bulbEnd = i;

  // the wire itself, dim
  const WIRE = Math.round(480 * A);
  for (let k = 0; k < WIRE; k++){
    const x = x0 + (k + rnd()) * (x1 - x0) / WIRE;
    put(i++, x, wireY(x) + (k % 2 ? 0.0012 : -0.0012), 0, 0, XMAS.wire);
  }

  // holly where the string hangs, and a gold star at the middle one
  const mid = SWAGS / 2;
  for (let h = 0; h <= SWAGS; h++){
    // the ends hang just off the glass: their holly comes in where it can be seen
    const hx = Math.max(-A + 0.035, Math.min(A - 0.035, x0 + h * w)), hy = TOP + 0.004;
    if (h === mid){
      // a five-pointed star, outline and a softer fill
      const R = 0.036, r = R * 0.42;
      for (let k = 0; k < 150; k++){
        const p = k / 150 * 10, j = Math.floor(p), f = p - j;
        const ra = j % 2 ? r : R, rb = j % 2 ? R : r;
        const aa = Math.PI / 2 + j * Math.PI / 5, ab = Math.PI / 2 + (j + 1) * Math.PI / 5;
        const px = Math.cos(aa) * ra * (1 - f) + Math.cos(ab) * rb * f, py = Math.sin(aa) * ra * (1 - f) + Math.sin(ab) * rb * f;
        put(i++, hx + px, hy - 0.012 + py, 0.02, 0, XMAS.gold);
      }
      for (let k = 0; k < 70; k++){
        const a = rnd() * Math.PI * 2, rr = Math.sqrt(rnd()) * r * 1.3;
        put(i++, hx + Math.cos(a) * rr, hy - 0.012 + Math.sin(a) * rr, 0.02, 0, XMAS.gold);
      }
      continue;
    }
    // two holly leaves, spiky-edged, fanned out along the string, three berries where they meet
    for (const side of [-1, 1]){
      const ang = side < 0 ? Math.PI + 0.32 : -0.32;
      for (let k = 0; k < 46; k++){
        const u = k < 30 ? (k % 15 + rnd()) / 15 : rnd();
        const hw = 0.0105 * Math.pow(Math.sin(Math.PI * u), 0.7) * (0.8 + 0.4 * Math.abs(Math.sin(u * Math.PI * 4.5)));
        const v = k < 30 ? (k < 15 ? hw : -hw) : (rnd() * 2 - 1) * hw * 0.8, L = 0.046 * u;
        put(i++, hx + Math.cos(ang) * L - Math.sin(ang) * v, hy - 0.008 + Math.sin(ang) * L + Math.cos(ang) * v, 0.015, 0, XMAS.leaf);
      }
    }
    for (let bb = 0; bb < 3; bb++){
      const bx = hx + (bb - 1) * 0.0075, by = hy - 0.012 - (bb === 1 ? 0.0055 : 0);
      for (let k = 0; k < 14; k++){
        const a = rnd() * Math.PI * 2, rr = Math.sqrt(rnd()) * 0.0048;
        put(i++, bx + Math.cos(a) * rr, by + Math.sin(a) * rr, 0.02, 0, XMAS.red);
      }
    }
  }

  // snowflakes: six arms, each with a pair of little branches; they fall and turn (flag 9)
  const FLAKES = 9, ARM = 11;
  for (let fl = 0; fl < FLAKES && i + 6 * ARM <= i1; fl++){
    const R = 0.04;
    for (let arm = 0; arm < 6; arm++){
      const a = arm * Math.PI / 3, ca = Math.cos(a), sa = Math.sin(a);
      for (let k = 0; k < ARM; k++){
        let lx, ly;
        if (k < 7){ lx = R * (k + 1) / 7; ly = 0; }
        else {
          const side = k % 2 ? 1 : -1, near = k < 9, base = R * (near ? 0.45 : 0.72), len = R * (near ? 0.3 : 0.2);
          lx = base + len * 0.5; ly = side * len * 0.87;
        }
        put(i++, ca * lx - sa * ly, sa * lx + ca * ly, fl + 0.5, 9, XMAS.snow);
      }
    }
  }
  away(i, i1);
  return {palette, bulbs: [bulbStart, bulbEnd, PER]};
}
