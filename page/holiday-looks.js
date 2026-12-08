'use strict';
// The holiday looks that move (see holiday.js: each draws every frame with dot(), about 3,000
// particles in all). The glass is x -aspect..aspect, y -1..1; widgets fill the corners and the shelf,
// so a look keeps to the top edge, the strip along the bottom and the middle, or stays sparse.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

const TAU = Math.PI * 2;
const hash1 = k => { const x = Math.sin(k * 12.9898 + 4.1) * 43758.5453; return x - Math.floor(x); };
const clamp01 = x => Math.min(1, Math.max(0, x));
const ease = (x, a, b) => { const u = clamp01((x - a) / (b - a)); return u * u * (3 - 2 * u); };

// A shape as n points, [x0, y0, x1, y1...]: draw(g) fills it white in a box from -1 to 1, y up.
function shapeDots(n, draw){
  const S = 220, cv = document.createElement('canvas'); cv.width = cv.height = S;
  const g = cv.getContext('2d', {willReadFrequently: true});
  g.fillStyle = g.strokeStyle = '#fff'; g.lineCap = g.lineJoin = 'round';
  g.translate(S / 2, S / 2); g.scale(S / 2, -S / 2);
  draw(g);
  return litDots(g, S, S, n, (x, y) => [x / S * 2 - 1, 1 - y / S * 2]);
}
// Words as n points, `height` tall a line and no wider than `width`, centered on 0,0.
function textDots(n, lines, height, width){
  const S = 160, cv = document.createElement('canvas'), g = cv.getContext('2d', {willReadFrequently: true});
  const font = k => `700 ${Math.round(S * k)}px "Helvetica Neue", Arial, sans-serif`;
  const wide = lines.map(([s, k]) => { g.font = font(k); return g.measureText(s).width; });
  const W = cv.width = Math.ceil(Math.max(...wide)) + 20, H = cv.height = Math.ceil(lines.reduce((h, [, k]) => h + S * k * 1.15, 0));
  g.fillStyle = '#fff'; g.textAlign = 'center'; g.textBaseline = 'middle';
  let y = 0;
  for (const [s, k] of lines){ g.font = font(k); g.fillText(s, W / 2, y + S * k * 0.6); y += S * k * 1.15; }
  const u = Math.min(height / S, width / W);
  return litDots(g, W, H, n, (x, y) => [(x - W / 2) * u, (H / 2 - y) * u]);
}
// Evenly spaced over the lit pixels, on a honeycomb as fine as n points allow, so small shapes and
// words read clearly; then shuffled, so any few of them (the glow draws every fourth) show it all.
function litDots(g, W, H, n, place){
  const px = g.getImageData(0, 0, W, H).data, on = (x, y) => px[((y | 0) * W + (x | 0)) * 4 + 3] > 120;
  let area = 0;
  for (let y = 0; y < H; y += 2) for (let x = 0; x < W; x += 2) if (on(x, y)) area += 4;
  let d = Math.sqrt(area / n * 1.1547), pts = [];
  for (let tries = 0; tries < 6 && area; tries++, d *= 1.03){
    pts = [];
    for (let y = d / 2, row = 0; y < H; y += d * 0.866, row++) for (let x = row % 2 ? d : d / 2; x < W; x += d) if (on(x, y)) pts.push([x, y]);
    if (pts.length <= n) break;
  }
  const count = pts.length, out = new Float32Array(n * 2);
  for (let k = count - 1; k > 0; k--){ const j = Math.floor(rnd() * (k + 1)); [pts[k], pts[j]] = [pts[j], pts[k]]; }
  for (let k = 0; k < n && count; k++){
    const [x, y] = pts[k % count], p = place(x + (rnd() - 0.5) * d * 0.15, y + (rnd() - 0.5) * d * 0.15);
    out[k*2] = p[0]; out[k*2+1] = p[1];
  }
  return out;
}
// a shape's points at (x, y), sx and sy big, turned by a
function stamp(pts, x, y, sx, sy, a, bright, color){
  const c = Math.cos(a), s = Math.sin(a);
  for (let k = 0; k < pts.length; k += 2){
    const u = pts[k] * sx, v = pts[k+1] * sy;
    dot(x + c * u - s * v, y + s * u + c * v, bright, color);
  }
}

// ---------- fireworks: New Year's and the Fourth ----------
function fireworks(per){
  const shells = [];
  let at = 1;
  return {
    launch(t, o = {}){
      const R = (o.big ? 0.2 : 0.11) * (0.8 + 0.6 * rnd());
      shells.push({x: (rnd() * 2 - 1) * aspect * 0.75, y: 0.25 + rnd() * 0.5, t0: t + 0.8, R, kind: [0, 0, 0, 1, 2, 2][Math.floor(rnd() * 6)],
                   c: o.colors[Math.floor(rnd() * o.colors.length)], c2: o.colors[Math.floor(rnd() * o.colors.length)], seed: rnd() * 900});
    },
    // one every `every` seconds or so
    keep(t, every, o){ if (t >= at){ this.launch(t, o); at = t + every * (0.6 + 0.8 * rnd()); } else at = Math.min(at, t + every * 1.4); },
    draw(t){
      for (let q = shells.length - 1; q >= 0; q--){
        const s = shells[q], a = t - s.t0, life = s.kind === 2 ? 3.2 : 2.3;
        if (a > life){ shells.splice(q, 1); continue; }
        if (a < 0){            // climbing, a short spark behind it
          for (let k = 0; k < 12; k++){ const u = -a / 0.8 + k * 0.02; dot(s.x + 0.004 * (hash1(k + s.seed) - 0.5), s.y - u * u * 0.55, 2.4 * (1 - k / 12), s.c); }
          continue;
        }
        const tilt = 0.35 + 0.5 * hash1(s.seed), fade = 1 - Math.pow(a / life, 1.6);
        for (let k = 0; k < per; k++){
          const h = hash1(k + s.seed), w = hash1(k * 1.7 + s.seed), ang = h * TAU;
          // a ball seen flat, a tilted ring, or a drooping willow
          const z = w * 2 - 1, flat = s.kind === 1 ? 1 : Math.sqrt(1 - z * z);
          let dx = Math.cos(ang) * flat, dy = Math.sin(ang) * flat * (s.kind === 1 ? tilt : 1);
          const lag = (k % 4) * 0.045, b = Math.max(0, a - lag);       // every spark draws a short tail
          const r = s.R * (1 - Math.exp(-3.2 * b)) * (s.kind === 2 ? 1.15 : 1);
          const fall = (s.kind === 2 ? 0.045 : 0.022) * b * b;
          const tw = a > life * 0.45 ? 0.35 + 1.1 * hash1(k * 3.1 + Math.floor(t * 14)) : 1;
          dot(s.x + dx * r, s.y + dy * r - fall, 4 * fade * tw * (1 - 0.2 * (k % 4)), k % 3 ? s.c : s.c2);
        }
        if (a < 0.12) for (let k = 0; k < 14; k++) dot(s.x + (rnd() - 0.5) * 0.02, s.y + (rnd() - 0.5) * 0.02, 4, s.c);
      }
    }
  };
}

// New Year's: gold bubbles and the odd burst; the last minute counted down in the middle of the glass;
// at midnight the count blows apart into fireworks and the new year.
HOLIDAY_MOVING.newyear = () => {
  const colors = [0, 1, 2, 3, 4, 5, 6, 7], fw = fireworks(250), COUNT = 1150;
  const now = new Date(), year = now.getMonth() === 0 ? now.getFullYear() : now.getFullYear() + 1, midnight = +new Date(year, 0, 1);
  const x = new Float32Array(COUNT), y = new Float32Array(COUNT), vx = new Float32Array(COUNT), vy = new Float32Array(COUNT);
  let said = '', want = null, blown = false;
  return {
    palette: [[1, 0.76, 0.25], [0.86, 0.92, 1], [1, 0.35, 0.5], [0.3, 0.55, 1], [0.3, 1, 0.5], [0.75, 0.4, 1], [1, 1, 1], [1, 0.5, 0.15]],
    step({t, dt, since, free}){
      const left = (midnight - Date.now()) / 1000, past = -left;
      const counting = left > 0 && left <= 60, party = past >= 0 && past < 180;
      const spell = (s, height) => { if (said !== s){ said = s; want = textDots(COUNT, [[s, 1]], height, aspect * 1.7); } };
      if (counting) spell(String(Math.ceil(left)), left <= 10 ? 0.62 : 0.5);
      else if (party && past > 2.2) spell(String(year), 0.42);
      if (want && free && (counting || (party && past < 120))){
        if (party && !blown && past < 2.2){
          blown = true;
          for (let k = 0; k < COUNT; k++){ const a = rnd() * TAU, v = 0.4 + 1.6 * rnd(); vx[k] = Math.cos(a) * v; vy[k] = Math.sin(a) * v; }
        }
        const flying = party && past < 2.2, beat = counting ? 1 + 0.07 * Math.pow(1 - (Math.ceil(left) - left), 3) : 1;
        for (let k = 0; k < COUNT; k++){
          if (flying){ vx[k] *= Math.exp(-1.6 * dt); vy[k] = vy[k] * Math.exp(-1.6 * dt) - 0.25 * dt; x[k] += vx[k] * dt; y[k] += vy[k] * dt; }
          else { const g = 1 - Math.exp(-(6 + 8 * hash1(k)) * dt); x[k] += (want[k*2] * beat - x[k]) * g; y[k] += (want[k*2+1] * beat + 0.14 - y[k]) * g; }
          dot(x[k], y[k], flying ? 3.5 * (1 - past / 2.4) : 2.2 + 0.8 * hash1(k + Math.floor(t * 5)), flying ? k % 8 : k % 5 ? 0 : 6);
        }
      }
      if (party) fw.keep(t, past < 30 ? 0.4 : 0.8, {big: true, colors});
      else if (!counting) fw.keep(t, since < 7 ? 0.8 : 13, {big: since < 7, colors});
      fw.draw(t);
      for (let k = 0; k < 90; k++){        // champagne
        const u = (hash1(k) + t / (16 + 14 * hash1(k + 50))) % 1;
        dot((hash1(k + 9) * 2 - 1) * aspect + 0.012 * Math.sin(t * 1.3 + k), -1.02 + u * 2.04, 1.7 * Math.sin(Math.PI * u) * (0.5 + 0.5 * Math.sin(t * 3 + k * 2.4)), 0);
      }
      return counting || (party && past < 120);
    }
  };
};

// The Fourth: bunting along the top, fireworks in three colors, more of them once it's dark.
HOLIDAY_MOVING.july4 = () => {
  const fw = fireworks(250), fan = [], half = shapeDots(300, g => { g.beginPath(); g.arc(0, 0, 1, Math.PI, TAU); g.fill(); });
  for (let k = 0; k < half.length; k += 2){
    // a half-circle hung flat side up: blue at the heart, then white, then red, pleated
    const u = half[k], v = half[k+1], r = Math.hypot(u, v);
    fan.push([u, v, r < 0.42 ? 2 : r < 0.72 ? 1 : 0, Math.cos(Math.atan2(v, u) * 18)]);
  }
  return {
    palette: [[1, 0.08, 0.1], [1, 1, 1], [0.12, 0.28, 1], [1, 0.75, 0.3], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]],
    step({t, since}){
      const n = Math.max(3, Math.round(aspect * 7)), w = 2 * aspect / n, dark = new Date().getHours() >= 21;
      fw.keep(t, since < 8 ? 0.7 : dark ? 4 : 11, {big: since < 8 || dark, colors: [0, 1, 2]});
      for (let f = 0; f < n; f++){
        const cx = -aspect + (f + 0.5) * w, sway = 0.004 * Math.sin(t * 0.9 + f * 1.1);
        for (const [u, v, c, pleat] of fan) dot(cx + u * w * 0.47 - v * sway, 0.992 + v * 0.075, (c === 1 ? 2 : 2.8) * (0.8 + 0.3 * pleat), c);
      }
      fw.draw(t);
    }
  };
};

// ---------- Valentine's ----------
// lub-dub, 0..1; her orb beats with it too (frame.js)
function heartbeat(t){ const u = (t * 0.95) % 1, b = (at, w) => Math.exp(-Math.pow((u - at) / w, 2)); return b(0.12, 0.05) + 0.6 * b(0.32, 0.06); }
HOLIDAY_MOVING.valentines = () => {
  const path = g => { g.beginPath(); g.moveTo(0, -0.9); g.bezierCurveTo(-1.5, 0.15, -0.75, 1.15, 0, 0.45); g.bezierCurveTo(0.75, 1.15, 1.5, 0.15, 0, -0.9); };
  const edge = shapeDots(130, g => { path(g); g.lineWidth = 0.1; g.stroke(); }), fill = shapeDots(70, g => { path(g); g.fill(); });
  return {
    palette: [[1, 0.08, 0.2], [1, 0.3, 0.5], [1, 0.55, 0.7], [0.9, 0.1, 0.45], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]],
    step({t}){
      const beat = heartbeat(t);
      for (let k = 0; k < 11; k++){
        const h = hash1(k), u = (k / 11 + h * 0.06 + t / (48 + 22 * hash1(k + 20))) % 1;
        const size = (0.026 + 0.034 * hash1(k + 40)) * (1 + 0.14 * beat);
        const x = (((k * 0.382 + h * 0.2) % 1) * 2 - 1) * aspect * 0.86 + 0.035 * Math.sin(t * 0.35 + k * 2), y = -1.1 + u * 2.2, a = 0.22 * Math.sin(t * 0.5 + k);
        stamp(edge, x, y, size, size, a, 2.4 + beat, k % 4);
        stamp(fill, x, y, size, size, a, 1.1 + 0.8 * beat, k % 4);
      }
    }
  };
};

// ---------- Pi Day ----------
// The digits go round the clock, or round her, and a gold pi hangs at the top.
HOLIDAY_MOVING.piday = () => {
  const PI = '3.14159265358979323846264338327', PER = 68;
  const glyph = Object.fromEntries([...'0123456789.'].map(d => [d, textDots(d === '.' ? 12 : PER, [[d, 1]], 0.085, 1)]));
  const sign = textDots(420, [['π', 1]], 0.17, 1);
  let cy = 0.17;
  return {
    palette: [[1, 0.78, 0.25], [0.45, 0.8, 1], [0.7, 0.6, 1], [0.4, 1, 0.8], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]],
    step({t, dt, since, mid}){
      // round the clock or round her; a widget in the middle gives them its place for a little while
      const borrow = cur === 'center_widget' && since < 20;
      stamp(sign, 0, 0.925, 1, 1, 0.05 * Math.sin(t * 0.6), 2.4, 0);
      if (mid < 0.02) return borrow;
      cy += ((HER_SCENES.includes(cur) ? lift : 0.17) - cy) * Math.min(1, dt * 3);
      const n = PI.length, turn = t * 0.06, shown = ease(since, 0, 4) * (n + 3), rx = Math.min(0.47, aspect * 0.88), ry = 0.31;
      for (let k = 0; k < n; k++){
        // written out one by one when someone walks up, then going round; 3 leads, and a light runs along them
        const a = Math.PI / 2 - (k + 0.5) / n * TAU - turn, on = clamp01(shown - k);
        const run = Math.exp(-Math.pow(((t * 5) % (n * 2) - k) / 2.2, 2));
        stamp(glyph[PI[k]], Math.cos(a) * rx, cy + Math.sin(a) * ry, 1, 1, 0, (1.8 + 2 * run) * on * mid, k < 2 ? 0 : 1 + k % 3);
      }
      return borrow;
    }
  };
};

// ---------- May the Fourth ----------
// A starfield, drifting; walking up jumps it to hyperspace. (And now and then it goes by itself.)
HOLIDAY_MOVING.maythe4th = () => {
  // every star is a point; in the jump the first few draw out into streaks
  const COUNT = 560, STREAKS = 125, TRAIL = 20, sx = new Float32Array(COUNT), sy = new Float32Array(COUNT), sz = new Float32Array(COUNT);
  const born = k => { const a = rnd() * TAU, r = 0.05 + 0.95 * Math.sqrt(rnd()); sx[k] = Math.cos(a) * r * 0.7; sy[k] = Math.sin(a) * r; };
  for (let k = 0; k < COUNT; k++){ born(k); sz[k] = 0.2 + 0.8 * rnd(); }
  const jumpAt = a => a < 0 ? 0 : Math.pow(ease(a, 0, 1.4), 2) * (1 - ease(a, 3.6, 4));
  return {
    palette: [[0.9, 0.95, 1], [0.6, 0.78, 1], [0.35, 0.6, 1], [1, 0.85, 0.6], [1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]],
    step({t, dt, since}){
      const jump = Math.max(jumpAt(since - 0.6), jumpAt(t % 420 - 400)), speed = 0.006 + 0.75 * jump;
      for (let k = 0; k < COUNT; k++){
        sz[k] -= speed * dt;
        if (sz[k] < 0.16){ born(k); sz[k] = 0.85 + 0.15 * rnd(); }
        const z = sz[k], near = 1 - z, tw = 0.7 + 0.3 * Math.sin(t * (0.8 + hash1(k) * 2) + k);
        const b = (1.1 + 2.4 * near * near) * tw, c = k % 11 === 0 ? 3 : k % 3 ? 0 : 1;
        if (jump < 0.02 || k >= STREAKS){ dot(sx[k] / z * 0.5, 0.14 + sy[k] / z * 0.5, b * (1 - 0.6 * jump), c); continue; }
        for (let j = 0; j < TRAIL; j++){
          const zj = z * (1 + 0.016 * jump * j);      // the same length of streak near and far, pointing at the middle
          dot(sx[k] / zj * 0.5, 0.14 + sy[k] / zj * 0.5, (b * (j ? 0 : 1 - jump) + (1 + 2.6 * near) * jump) * (1 - 0.75 * j / TRAIL), j < 5 ? 0 : j < 12 ? 1 : 2);
        }
      }
    }
  };
};

// ---------- Halloween ----------
// Bats asleep along the top, who scatter when someone walks up and come back to hang; fog and a
// jack-o'-lantern along the bottom; and, rarely, the middle of the glass goes dark and something looks back.
HOLIDAY_MOVING.halloween = () => {
  const both = (g, draw) => { for (const s of [1, -1]){ g.save(); g.scale(s, 1); draw(g); g.restore(); } };
  const poly = (g, ps) => { g.beginPath(); ps.forEach(([x, y], k) => k ? g.lineTo(x, y) : g.moveTo(x, y)); g.closePath(); g.fill(); };
  const PER = 130;
  const flying = shapeDots(PER, g => {
    g.beginPath(); g.ellipse(0, -0.02, 0.1, 0.24, 0, 0, TAU); g.fill();
    both(g, g => {
      poly(g, [[0.02, 0.18], [0.1, 0.38], [0.12, 0.12]]);
      g.beginPath(); g.moveTo(0.05, 0.12); g.quadraticCurveTo(0.3, 0.2, 0.42, 0.46); g.quadraticCurveTo(0.85, 0.4, 1, -0.1);
      g.quadraticCurveTo(0.82, 0.02, 0.72, -0.16); g.quadraticCurveTo(0.56, 0.0, 0.44, -0.24); g.quadraticCurveTo(0.3, -0.04, 0.05, -0.18); g.fill();
    });
  });
  // the same bat head down, its wings wrapped round it
  const asleep = shapeDots(PER, g => {
    g.beginPath(); g.moveTo(0, 0.95); g.bezierCurveTo(0.5, 0.6, 0.45, -0.3, 0.1, -0.5); g.lineTo(-0.1, -0.5); g.bezierCurveTo(-0.45, -0.3, -0.5, 0.6, 0, 0.95); g.fill();
    g.beginPath(); g.arc(0, -0.6, 0.2, 0, TAU); g.fill();
    both(g, g => poly(g, [[0.03, -0.72], [0.17, -0.98], [0.2, -0.62]]));
  });
  const shell = shapeDots(330, g => {
    g.lineWidth = 0.07;
    for (const rx of [0.28, 0.62, 0.95]){ g.beginPath(); g.ellipse(0, -0.1, rx, 0.72, 0, 0, TAU); g.stroke(); }
  });
  const face = shapeDots(190, g => {
    both(g, g => poly(g, [[0.18, 0.1], [0.58, 0.1], [0.38, 0.42]]));
    poly(g, [[-0.07, -0.08], [0.07, -0.08], [0, 0.08]]);
    poly(g, [[-0.66, -0.2], [-0.4, -0.3], [-0.28, -0.2], [-0.14, -0.34], [0.14, -0.34], [0.28, -0.2], [0.4, -0.3], [0.66, -0.2], [0.36, -0.58], [0.18, -0.48], [0, -0.62], [-0.18, -0.48], [-0.36, -0.58]]);
  });
  const stem = shapeDots(26, g => poly(g, [[-0.09, 0.6], [0.09, 0.6], [0.2, 0.98], [0.04, 0.98]]));
  const lid = shapeDots(60, g => { g.beginPath(); g.ellipse(0, 0, 1, 0.5, 0, 0, TAU); g.fill(); });
  const eyes = {at: 25 + rnd() * 30, x: 0, y: 0};
  return {
    palette: [[0.5, 0.25, 1], [1, 0.4, 0.03], [1, 0.72, 0.15], [0.35, 0.5, 0.42], [0.3, 0.8, 0.2], [1, 0.85, 0.3], [0.45, 0.35, 0.6], [1, 0.1, 0.05]],
    step({t, since, free}){
      const n = Math.max(5, Math.round(aspect * 17));
      for (let b = 0; b < n; b++){
        const h = hash1(b), h2 = hash1(b + 30), off = h * 0.7, back = 8 + h2 * 4;
        const out = ease(since, off, off + 0.8) * (1 - ease(since, back, back + 2));
        const hx = -aspect + (b + 0.5) * 2 * aspect / n + (h - 0.5) * 0.02, hy = 0.957 - 0.014 * h2;
        const w = since * (0.9 + 0.5 * h) + h2 * TAU;
        const x = hx + (aspect * 0.85 * Math.sin(w * 1.1 + h * 9) - hx) * out, y = hy + (0.2 + 0.6 * Math.sin(w * 0.8 + h2 * 5) + 0.05 * Math.sin(w * 5) - hy) * out;
        const flap = 0.76 + 0.24 * Math.sin(t * (9 + 3 * h) + b), size = 0.04 + (0.04 + 0.03 * h2) * out, sway = 0.07 * Math.sin(t * 0.8 + b) * (1 - out);
        const tilt = sway + 0.25 * Math.cos(w * 1.1 + h * 9) * out, c = Math.cos(tilt), s = Math.sin(tilt);
        for (let k = 0; k < PER; k++){
          const u = (asleep[k*2] * (1 - out) + flying[k*2] * flap * out) * size, v = (asleep[k*2+1] * (1 - out) + (flying[k*2+1] + Math.abs(flying[k*2]) * (0.8 - flap) * 1.3) * out) * size;
          dot(x + c * u - s * v, y + s * u + c * v, 2.0 + 0.7 * out, 0);
        }
        const open = out > 0.5 || (t * 0.13 + h * 5) % 1 < 0.12;        // one eye on the room
        if (open) for (const e of [-1, 1]) for (let q = 0; q < 2; q++) dot(x + e * 0.005, y + (out > 0.5 ? 0.006 : -0.02), 3, 1);
      }
      // fog
      for (let k = 0; k < 520; k++){
        const h = hash1(k * 1.9), x = ((h + t * (0.004 + 0.008 * hash1(k + 70))) % 1 * 2 - 1) * (aspect + 0.1), low = Math.pow(hash1(k + 11), 1.8);
        dot(x, -1 + low * 0.15 + 0.014 * Math.sin(x * 9 + t * 0.35 + k), 3 * (1 - low) * (0.6 + 0.4 * Math.sin(x * 6 - t * 0.25)), k % 3 ? 3 : 6);
      }
      // the lantern, its candle guttering
      const flame = 0.8 + 0.2 * Math.sin(t * 9) * Math.sin(t * 5.3) + 0.15 * (hash1(Math.floor(t * 11)) - 0.5), px = aspect * 0.66, py = -0.922, r = 0.066;
      stamp(shell, px, py, r * 1.1, r, 0, 1.7, 1); stamp(stem, px, py, r, r, 0, 2, 4); stamp(face, px, py, r * 1.1, r, 0, 3.4 * flame, 2);
      // the eyes, minutes apart: the middle of the glass goes dark, and then they open
      if (t > eyes.at + 7){ eyes.at = t + 240 + rnd() * 400; }
      else if (t > eyes.at && free){
        if (t - eyes.at < 0.1){ eyes.x = (rnd() - 0.5) * aspect * 0.9; eyes.y = 0.05 + rnd() * 0.2; }
        const a = t - eyes.at - 0.8, blink = 1 - ease(a, 2.6, 2.7) * (1 - ease(a, 2.78, 2.9)) - ease(a, 4.4, 4.5) * (1 - ease(a, 4.58, 4.7));
        const open = ease(a, 0, 1.2) * (1 - ease(a, 5.6, 6.1)) * Math.max(0, blink), look = 0.004 * Math.sin(a * 1.4);
        if (open > 0.03) for (const e of [-1, 1]){
          for (let k = 0; k < lid.length; k += 2) if (Math.abs(lid[k] * 0.026 - look) > 0.0045) dot(eyes.x + e * 0.045 + lid[k] * 0.026, eyes.y + lid[k+1] * 0.026 * open + e * lid[k] * 0.006, 2.6 * Math.min(1, open * 2), 5);
        }
        return true;
      }
    }
  };
};

// ---------- Thanksgiving ----------
// Leaves come down and lie along the bottom of the glass; a turkey runs through them now and then,
// and whenever someone walks up.
HOLIDAY_MOVING.thanksgiving = () => {
  const leaf = shapeDots(44, g => {       // a maple leaf, near enough at this size
    g.beginPath();
    for (let k = 0; k <= 10; k++){ const a = Math.PI / 2 + k / 10 * TAU, r = k % 2 ? 0.42 : k === 0 || k === 10 ? 0.95 : 0.8; g[k ? 'lineTo' : 'moveTo'](Math.cos(a) * r, Math.sin(a) * r); }
    g.fill(); g.lineWidth = 0.08; g.beginPath(); g.moveTo(0, -0.3); g.lineTo(0.05, -1); g.stroke();
  });
  const PILE = 34, pile = Array.from({length: PILE}, (_, k) => ({u: (k + 0.5) / PILE * 2 - 1 + (hash1(k) - 0.5) * 0.04, y: -0.985 + 0.035 * hash1(k + 5), a: hash1(k + 9) * TAU, s: 0.02 + 0.009 * hash1(k + 13), c: k % 5, up: 0, v: 0}));
  // the turkey, facing right
  const oval = (n, x, y, rx, ry, a = 0) => shapeDots(n, g => { g.beginPath(); g.ellipse(x, y, rx, ry, a, 0, TAU); g.fill(); });
  const feathers = Array.from({length: 7}, (_, k) => { const a = 0.5 * Math.PI + (k + 0.4) * 0.3 - 0.15; return oval(40, -0.3 + Math.cos(a) * 0.5, 0.02 + Math.sin(a) * 0.5, 0.34, 0.1, a); });
  const body = oval(150, -0.08, -0.16, 0.46, 0.34), wing = oval(46, -0.16, -0.14, 0.24, 0.15, -0.3);
  const neck = shapeDots(44, g => { g.lineWidth = 0.15; g.beginPath(); g.moveTo(0.25, -0.05); g.quadraticCurveTo(0.5, 0.1, 0.46, 0.46); g.stroke(); });
  const head = oval(34, 0.5, 0.52, 0.13, 0.11), beak = shapeDots(12, g => { g.beginPath(); g.moveTo(0.6, 0.58); g.lineTo(0.82, 0.48); g.lineTo(0.6, 0.44); g.fill(); }), wattle = oval(14, 0.62, 0.36, 0.045, 0.11);
  const run = {at: 0, dir: 1, seen: -1};
  return {
    palette: [[1, 0.42, 0.05], [0.95, 0.16, 0.06], [1, 0.7, 0.12], [0.7, 0.28, 0.08], [0.85, 0.5, 0.15], [0.55, 0.26, 0.1], [1, 0.8, 0.2], [1, 1, 1]],
    step({t, dt, since}){
      if (since < 0.5 && t - run.seen > 1){ run.at = t + 1; run.seen = t; run.dir = rnd() < 0.5 ? 1 : -1; }
      const a = t - run.at, T = 5.5, going = a >= 0 && a < T, span = aspect + 0.2;
      if (a > T){ run.at = t + 50 + rnd() * 80; run.dir *= -1; }
      const tx = run.dir * (-span + 2 * span * a / T), hop = Math.abs(Math.sin(a * 11));
      for (const l of pile){
        const x = l.u * aspect * 1.02, d = Math.abs(x - tx);
        if (going && d < 0.07 && l.up < 0.01) l.v = 0.25 + 0.3 * rnd();      // kicked up as it goes by
        l.v -= 0.7 * dt; l.up = Math.max(0, l.up + l.v * dt); if (!l.up) l.v = 0;
        if (l.up) l.a += 5 * dt * run.dir;
        stamp(leaf, x, l.y + l.up, l.s, l.s, l.a, 2, l.c);
      }
      for (let k = 0; k < 13; k++){
        const h = hash1(k + 60), u = (k / 13 + h * 0.05 + t / (20 + 14 * h)) % 1, sw = t * (0.9 + 0.5 * h) + k * 2;
        const x = (((k * 0.618 + h * 0.1) % 1) * 2 - 1) * aspect * 0.92 + 0.06 * Math.sin(sw), s = 0.02 + 0.011 * hash1(k + 80);
        stamp(leaf, x, 1.06 - u * 2.03, s * (0.35 + 0.65 * Math.abs(Math.cos(sw * 0.7))), s, 0.9 * Math.sin(sw) + h * 6, 2.2, k % 5);
      }
      if (!going) return;
      const S = 0.092, y = -0.895 + 0.012 * hop, sx = S * run.dir, lean = -0.12 * run.dir + 0.05 * Math.sin(a * 11), bob = 0.006 * Math.sin(a * 22);
      feathers.forEach((f, k) => stamp(f, tx, y, sx, S, lean, 2.5, [1, 2, 0][k % 3]));
      stamp(body, tx, y, sx, S, lean, 2.1, 5); stamp(wing, tx, y, sx, S, lean, 2, 4);
      for (const [p, c] of [[neck, 3], [head, 3], [beak, 6], [wattle, 1]]) stamp(p, tx + bob * run.dir, y, sx, S, lean, 2.8, c);
      for (const leg of [0, Math.PI]){
        const sw = 0.7 * Math.sin(a * 11 + leg);
        for (let k = 0; k < 12; k++){ const u = k / 11; dot(tx + run.dir * (Math.sin(sw) * u * 0.036 + (k > 9 ? 0.006 * (k - 9) : 0)), y - 0.04 - Math.cos(sw) * u * 0.034, 2.6, 6); }
      }
    }
  };
};

// ---------- birthdays ----------
// Balloons all day; confetti and the name when someone walks up.
HOLIDAY_MOVING.birthday = ({name}) => {
  const rim = shapeDots(100, g => { g.lineWidth = 0.07; g.beginPath(); g.ellipse(0, 0.06, 0.74, 0.9, 0, 0, TAU); g.stroke(); });
  const fill = shapeDots(60, g => { g.beginPath(); g.ellipse(0, 0.06, 0.7, 0.86, 0, 0, TAU); g.fill(); g.beginPath(); g.moveTo(0, -0.82); g.lineTo(0.13, -1); g.lineTo(-0.13, -1); g.fill(); });
  const shine = shapeDots(12, g => { g.lineWidth = 0.1; g.beginPath(); g.arc(0, 0.1, 0.5, 2.0, 2.7); g.stroke(); });
  const WORDS = 1600, lines = name ? [['Happy birthday', 0.62], [name, 1]] : [['Happy', 0.8], ['birthday!', 0.8]];
  const words = textDots(WORDS, lines, 0.26, aspect * 1.72);
  return {
    palette: [[1, 0.15, 0.2], [1, 0.72, 0.1], [0.15, 0.85, 0.35], [0.2, 0.5, 1], [0.8, 0.3, 1], [1, 0.4, 0.7], [1, 1, 1], [0.2, 0.9, 1]],
    step({t, since, free}){
      for (let k = 0; k < 5; k++){
        const h = hash1(k + 3), u = (k / 5 + h * 0.05 + t / (44 + 20 * h)) % 1, size = 0.046 + 0.016 * hash1(k + 8);
        const x = (((k * 0.618 + 0.15) % 1) * 2 - 1) * aspect * 0.84 + 0.03 * Math.sin(t * 0.5 + k * 2), y = -1.15 + u * 2.4, a = 0.1 * Math.sin(t * 0.6 + k), c = [0, 1, 3, 2, 5, 4, 7][k];
        stamp(rim, x, y, size, size, a, 2.5, c); stamp(fill, x, y, size, size, a, 1.3, c); stamp(shine, x, y, size, size, a, 2.4, 6);
        for (let j = 0; j < 22; j++){ const v = j / 21; dot(x + size * a + 0.007 * v * Math.sin(v * 8 - t * 1.6 + k), y - size - v * 0.085, 1, 6); }
      }
      if (since < 9) for (let k = 0; k < 430; k++){          // thrown up from both bottom corners, fluttering down
        const side = k % 2 ? 1 : -1, a = since - 0.4 - 0.5 * hash1(k + 5), h = hash1(k), g2 = hash1(k + 17);
        if (a < 0) continue;
        const push = 1 - Math.exp(-2.2 * a), x = side * aspect * (1 - push * (0.1 + 1.6 * h)) + 0.02 * Math.sin(a * 5 + k), y = -0.95 + push * (0.8 + 1.1 * g2) - 0.1 * a - 0.013 * a * a;
        dot(x, y, 3.2 * Math.abs(Math.sin(a * (4 + 4 * h) + k)) * (1 - ease(since, 6.5, 9)), k % 8);
      }
      const on = free ? ease(since, 0.8, 2.4) * (1 - ease(since, 24, 26)) : 0;
      if (on > 0) for (let k = 0; k < WORDS; k++){
        // the words gather out of a cloud, and glitter
        const far = 1 - on, ang = hash1(k) * TAU, r = far * (0.2 + 0.7 * hash1(k + 7)), wx = words[k*2], wy = words[k*2+1];
        dot(wx + Math.cos(ang) * r, 0.15 + wy + Math.sin(ang) * r, (2.2 + 1.4 * Math.pow(hash1(k * 1.3 + Math.floor(t * 4)), 6)) * on, Math.floor((wx / aspect + 1) * 3.99 + t * 0.25) % 6);
      }
      return since < 26;
    }
  };
};
