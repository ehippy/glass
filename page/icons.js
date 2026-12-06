'use strict';
// Bootstrap Icons and the weather icons.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- Bootstrap Icons (vendor/bootstrap-icons, MIT) ----------
// Widgets name an icon; it's drawn from the vendored sprite as canvas paths,
// so it can go into particles or crisp text alike. Path data is parsed once per icon, on use.
const BI = {d: null, paths: new Map(), ready: 0};
fetch('vendor/bootstrap-icons/bootstrap-icons.svg').then(r => r.text()).then(text => {
  const d = new Map();
  for (const sym of new DOMParser().parseFromString(text, 'image/svg+xml').querySelectorAll('symbol')) d.set(sym.id, sym);
  BI.d = d; BI.ready = 1;     // widgets drawn without their icon redraw (see syncWidgets)
  if (cur === 'weather_week') renderWeek();   // the week board drew its rows before the sprite existed
}).catch(e => console.warn('icons:', e));
const hasIcon = name => !!(name && BI.d && BI.d.has(name));
function iconPaths(name){
  if (BI.paths.has(name)) return BI.paths.get(name);
  const parts = [];
  for (const el of BI.d.get(name).children){
    const n = k => +el.getAttribute(k) || 0, p = new Path2D();
    if (el.tagName === 'path') p.addPath(new Path2D(el.getAttribute('d')));
    else if (el.tagName === 'circle') p.arc(n('cx'), n('cy'), n('r'), 0, Math.PI * 2);
    else if (el.tagName === 'rect') p.roundRect(n('x'), n('y'), n('width'), n('height'), n('rx'));
    else continue;
    parts.push([p, el.getAttribute('fill-rule') || 'nonzero']);
  }
  BI.paths.set(name, parts);
  return parts;
}
// the icon filling a size x size square centered at cx, cy, in the context's fill style
function drawIcon(g, name, cx, cy, size){
  if (!hasIcon(name) || !g.fill) return false;
  g.save(); g.translate(cx - size / 2, cy - size / 2); g.scale(size / 16, size / 16);
  for (const [p, rule] of iconPaths(name)) g.fill(p, rule);
  g.restore();
  return true;
}
// filled, friendly weather icons; the swarm fills whatever is lit
const WEATHER_ICONS = ['sun', 'moon', 'partly', 'cloud', 'fog', 'rain', 'snow', 'storm'];
function drawWeatherIcon(g, kind, cx, cy, s){
  g.save();
  g.lineCap = 'round'; g.lineJoin = 'round'; g.lineWidth = s * 0.07;
  const disc = (x, y, r, color) => { g.fillStyle = color || '#fff'; g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fill(); };
  const cloud = (x, y, k, color) => {
    disc(x - 0.2 * s * k, y + 0.03 * s * k, 0.17 * s * k, color);
    disc(x + 0.04 * s * k, y - 0.07 * s * k, 0.24 * s * k, color);
    disc(x + 0.25 * s * k, y + 0.05 * s * k, 0.15 * s * k, color);
    g.fillStyle = color || '#fff'; g.fillRect(x - 0.2 * s * k, y + 0.03 * s * k, 0.45 * s * k, 0.17 * s * k);
  };
  const sun = (x, y, k) => {
    disc(x, y, 0.2 * s * k);
    g.strokeStyle = '#fff';
    for (let i = 0; i < 8; i++){
      const a = i / 8 * Math.PI * 2;
      g.beginPath(); g.moveTo(x + Math.cos(a) * 0.3 * s * k, y + Math.sin(a) * 0.3 * s * k);
      g.lineTo(x + Math.cos(a) * 0.42 * s * k, y + Math.sin(a) * 0.42 * s * k); g.stroke();
    }
  };
  const below = (fn) => { g.strokeStyle = '#fff'; g.fillStyle = '#fff'; fn(cy + 0.32 * s); };
  if (kind === 'sun') sun(cx, cy, 1);
  else if (kind === 'moon'){ disc(cx, cy, 0.3 * s); disc(cx + 0.16 * s, cy - 0.1 * s, 0.26 * s, '#000'); }
  else if (kind === 'partly'){ sun(cx + 0.14 * s, cy - 0.14 * s, 0.75); cloud(cx - 0.04 * s, cy + 0.06 * s, 1.12, '#000'); cloud(cx - 0.04 * s, cy + 0.06 * s, 1); }
  else if (kind === 'fog'){
    g.strokeStyle = '#fff';
    [-0.16, 0, 0.16].forEach((dy, i) => { g.beginPath(); g.moveTo(cx - (0.36 - i * 0.06) * s, cy + dy * s); g.lineTo(cx + (0.36 - i * 0.04) * s, cy + dy * s); g.stroke(); });
  } else {
    cloud(cx, cy - 0.06 * s, 1);
    if (kind === 'rain') below(y => [-0.18, 0, 0.18].forEach(dx => { g.beginPath(); g.moveTo(cx + dx * s, y - 0.04 * s); g.lineTo(cx + (dx - 0.06) * s, y + 0.1 * s); g.stroke(); }));
    if (kind === 'snow') below(y => [-0.18, 0, 0.18].forEach((dx, i) => disc(cx + dx * s, y + (i % 2 ? 0.08 : 0) * s, 0.045 * s)));
    if (kind === 'storm') below(y => { g.beginPath(); g.moveTo(cx + 0.04 * s, y - 0.06 * s); g.lineTo(cx - 0.08 * s, y + 0.06 * s); g.lineTo(cx + 0.02 * s, y + 0.06 * s); g.lineTo(cx - 0.06 * s, y + 0.2 * s); g.stroke(); });
  }
  g.restore();
}
