'use strict';
// Full-screen views: one widget and notes; the crisp layer and hints.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

const esc = t => String(t).replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'})[c]);
const titleCase = w => w ? w[0].toUpperCase() + w.slice(1) : w;
// ---------- one widget, full screen ----------
// "Show the AI server": any sender's widget, large, with everything it has (every row of a list,
// the whole trend). Only on request: senders can't put themselves here. Words are crisp here;
// its graphics (icon, trend line, arc, bar) are particles, drawn by build('widget').
// You asked for it, so it stays until you dismiss it: once its sender stops refreshing it (its ttl
// runs out, as Eats' do after five minutes), the last copy holds. Music is the exception: when the
// song ends it's over, so the view closes.
let bigTarget = null, bigLast = null;
function bigWidget(){
  if (!bigTarget) return null;
  const now = Date.now();
  if (bigTarget === 'local/agenda') return {kind:'list', ...GlassWidgets.agendaList(agendaLive, now, 12)};
  const w = externalWidgets.find(w => `sender/${w.source}/${w.id}` === bigTarget && w.expires_ms > now);
  if (w) return (bigLast = w);
  return bigLast && bigLast.kind !== 'now_playing' && `sender/${bigLast.source}/${bigLast.id}` === bigTarget ? bigLast : null;
}
// where the graphics go, in text-canvas pixels (shared by the layer and the particles)
function bigLayout(){
  const CW = Math.max(64, Math.round(960 * aspect)), x = WX + 10, w = CW - x * 2;
  return {CW, icon:[CW / 2, 168, 58], head:214, x, w,
    trend:{x, y:470, w, h:300}, meter:{cx:CW / 2, cy:560, r:Math.min(210, w * 0.42)}, bar:{x, y:600, w}};
}
function renderBig(){
  const el = document.getElementById('bigw');
  if (cur !== 'widget'){ el.classList.remove('show'); return; }
  const w = bigWidget(), L = bigLayout();
  if (!w){ el.classList.remove('show'); return; }
  el.style.fontFamily = FACE;
  const num = v => Number.isFinite(+v) ? +v : v;
  const hero = (text, top, size) => `<div class="hero" style="top:${top}px;font-size:${size}px">${esc(text)}</div>`;
  const sub = (text, top) => text ? `<div class="sub" style="top:${top}px">${esc(text)}</div>` : '';
  let html = `<div class="head" style="top:${L.head}px">${esc(String(w.label || w.title || '').toUpperCase())}</div>`;
  // what the numbers cover, or how old they are: a board read off a feed says which, because a
  // board that stopped refreshing otherwise looks exactly like a quiet house
  if (w.detail && (w.kind === 'list' || w.kind === 'trend'))
    html += `<div class="head" style="top:${L.head + 26}px;opacity:.75">${esc(String(w.detail).toUpperCase())}</div>`;
  if (w.kind === 'stat') html += hero(w.value, 330, 128);
  else if (w.kind === 'countdown') html += hero(GlassWidgets.countdownText(w.ends_ms, Date.now()), 330, 128);
  else if (w.kind === 'progress') html += hero(`${Math.round(w.percent)}%`, 330, 128) + sub(w.detail, 480);
  else if (w.kind === 'meter'){
    const m = L.meter;
    // the number inside the arc, its unit under it
    html += hero(`${num(w.value)}`, m.cy - 52, 80) + sub(String(w.unit || '').trim(), m.cy + 36) +
      `<div class="small" style="left:${m.cx - m.r}px;top:${m.cy + m.r * 0.75}px">${esc(w.min ?? 0)}</div>` +
      `<div class="small" style="left:${m.cx + m.r - 30}px;top:${m.cy + m.r * 0.75}px">${esc(w.max ?? 100)}</div>`;
  } else if (w.kind === 'trend'){
    const pts = w.points || [], last = pts[pts.length - 1], t = L.trend;
    html += hero(`${num(last)}${w.unit || ''}`, 280, 104) +
      `<div class="small" style="left:${t.x}px;top:${t.y - 26}px">high ${esc(Math.max(...pts))}${esc(w.unit || '')}</div>` +
      `<div class="small" style="left:${t.x}px;top:${t.y + t.h + 10}px">low ${esc(Math.min(...pts))}${esc(w.unit || '')}</div>`;
  } else if (w.kind === 'now_playing') html += `<div class="sub" style="top:360px;font-size:42px;color:#f5f5f5">${esc(w.title || '')}</div>` + sub(w.artist, 430);
  else if (w.kind === 'gauges'){
    // two to a row: an SVG ring filled to the value with the reading inside, the label under it,
    // then its history as a sparkline
    const cw = L.w / 2, R = 78, C = 2 * Math.PI * R, arc = 0.75 * C;
    html += (w.detail ? `<div class="head" style="top:${L.head + 20}px;opacity:.8">${esc(String(w.detail).toUpperCase())}</div>` : '') +
      (w.gauges || []).map((g, k) => {
        const x = L.x + (k % 2) * cw, y = 290 + Math.floor(k / 2) * 300;
        const color = g.state === 'error' ? '#ff6b6b' : g.state === 'warn' ? '#f0be28' : '#f5f5f5';
        const f = Math.max(0.01, Math.min(1, (+g.value || 0) / 100));
        const pts = Array.isArray(g.points) && g.points.length > 1 ? g.points : null;
        let spark = '';
        if (pts){
          const hi0 = Math.max(...pts), lo0 = Math.min(...pts), span = Math.max(hi0 - lo0, 10), lo = (hi0 + lo0) / 2 - span / 2, sw = 170, sh = 34;
          const xy = pts.map((p, n) => [n / (pts.length - 1) * sw, sh - 3 - (p - lo) / span * (sh - 6)]);
          const [lx, ly] = xy[xy.length - 1];
          spark = `<svg width="${sw + 8}" height="${sh}" viewBox="-4 0 ${sw + 8} ${sh}" style="display:block;margin:14px auto 0">` +
            `<polyline points="${xy.map(([a, b]) => `${a.toFixed(1)},${b.toFixed(1)}`).join(' ')}" fill="none" stroke="${color}" stroke-opacity=".75" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round"/>` +
            `<circle cx="${lx.toFixed(1)}" cy="${ly.toFixed(1)}" r="4" fill="${color}"/></svg>`;
        }
        return `<div style="position:absolute;left:${x}px;top:${y}px;width:${cw}px;text-align:center">` +
          `<div style="position:relative;width:${2 * R + 24}px;height:${2 * R + 24}px;margin:0 auto">` +
          `<svg width="${2 * R + 24}" height="${2 * R + 24}" viewBox="0 0 ${2 * R + 24} ${2 * R + 24}" style="position:absolute;inset:0">` +
          `<g transform="rotate(135 ${R + 12} ${R + 12})" fill="none" stroke-linecap="round">` +
          `<circle cx="${R + 12}" cy="${R + 12}" r="${R}" stroke="#2e2e2e" stroke-width="10" stroke-dasharray="${arc.toFixed(1)} ${C.toFixed(1)}"/>` +
          `<circle cx="${R + 12}" cy="${R + 12}" r="${R}" stroke="${color}" stroke-width="10" stroke-dasharray="${(arc * f).toFixed(1)} ${C.toFixed(1)}"/></g></svg>` +
          `<div style="position:absolute;inset:0;display:flex;align-items:center;justify-content:center;font-weight:300;font-size:${String(g.text).length > 4 ? 38 : 46}px;white-space:nowrap;color:${color}">${esc(g.text)}</div></div>` +
          `<div style="margin-top:2px;font:var(--caps);letter-spacing:var(--caps-spacing);color:#9a9a9a">${esc(String(g.label).toUpperCase())}</div>${spark}</div>`;
      }).join('');
  }
  else if (w.kind === 'story'){
    // a news story: its picture as wide as the glass, the headline under it, then its summary
    const top = L.head + 34, picH = w.art ? Math.round(Math.min(380, L.w / artAspect(w.art))) : 0;
    html += (w.detail ? `<div class="head" style="top:${L.head + 20}px;opacity:.8">${esc(String(w.detail).toUpperCase())}</div>` : '') +
      (w.art ? `<img src="${esc(w.art)}" alt="" style="position:absolute;left:${L.x}px;top:${top + 24}px;width:${L.w}px;height:${picH}px;object-fit:cover;border-radius:6px;opacity:.92">` : '') +
      `<div style="position:absolute;left:${L.x}px;width:${L.w}px;top:${top + 24 + picH + (picH ? 28 : 40)}px">` +
      `<div style="font-weight:600;font-size:40px;line-height:1.18;color:#f5f5f5">${esc(w.headline || '')}</div>` +
      (w.sub ? `<div style="margin-top:18px;font-size:26px;line-height:1.35;color:#b8b8b8">${esc(w.sub)}</div>` : '') + `</div>`;
  }
  else if (w.kind === 'gallery'){
    // a gallery full screen: its picture as big as the glass allows below the caption, whole, and
    // its line under it; the next one every `seconds` (frame.js re-renders on the turn)
    const g = GlassWidgets.galleryAt(w, Date.now());
    bigGalleryAt = g?.k;   // what is up, so the tick redraws only on a turn
    if (g){
      const a = artAspect(g.art), top = L.head + 40, bottom = 960 - (g.caption ? 150 : 90);
      const pw = Math.round(Math.min(L.w, (bottom - top) * a)), ph = Math.round(pw / a);
      const y = Math.round(top + (bottom - top - ph) / 2);
      html += (g.n > 1 ? `<div class="head" style="top:${L.head + 20}px;opacity:.8">${g.k + 1} / ${g.n}</div>` : '') +
        `<img class="gal" src="${esc(g.art)}" alt="" style="left:${Math.round(L.x + (L.w - pw) / 2)}px;top:${y}px;width:${pw}px;height:${ph}px">` +
        (g.caption ? sub(g.caption, y + ph + 26) : '');
    }
  }
  else if (w.kind === 'list' && (w.items || []).some(i => i.art || i.kicker || i.sub)){
    // A board: who the row belongs to over its words, what its number counts under it, and the
    // picture the row is about at its left (Eats' week board sends its day over its dish the same
    // way, only without a field for it, so a text with " · " in it still splits in two).
    const R = bigRows(w, L);
    const art = a => /^\/(?:art\/[a-f0-9]+|uploads\/[A-Za-z0-9_-]+\/[A-Za-z0-9_-]+-[a-f0-9]+)\.jpg(?:\?a=[0-9.]+)?$/.test(a || '');
    const rows = w.items.slice(0, R.fit).map(i => {
      const [day, dish] = !i.kicker && String(i.text).includes(' \u00B7 ') ? String(i.text).split(' \u00B7 ') : ['', String(i.text)];
      const kick = i.kicker || day, text = i.kicker ? String(i.text) : dish;
      const pic = R.art ? (art(i.art) ? `<img class="pic" src="${esc(i.art)}" alt="">` : '<span class="pic"></span>') : '';
      const v = i.value || i.sub
        ? `<span class="v">${i.value ? esc(i.value) : ''}${i.sub ? `<i>${esc(String(i.sub).toUpperCase())}</i>` : ''}</span>` : '';
      return `<div class="row ${esc(i.state || '')}">${pic}<span class="t">${kick ? `<b>${esc(String(kick).toUpperCase())}</b>` : ''}${esc(text)}</span>${v}</div>`;
    }).join('');
    html += `<div class="rows ${R.art ? 'menu' : 'board'}${(w.items || []).some(i => Array.isArray(i.points) && i.points.length > 1) ? ' sparks' : ''}" style="left:${L.x}px;top:${R.top}px;width:${L.w}px">${rows}</div>`;
  }
  else if (w.kind === 'list' || w.kind === 'checklist'){
    const R = bigRows(w, L);
    const rows = (w.items || []).map(i => {
      const state = w.kind === 'checklist' ? (i.ok ? 'done' : 'todo') : (i.state || 'running');
      const dot = w.kind === 'checklist' || i.state || i.source ? `<span class="dot ${esc(state)}"></span>` : '';
      return `<div class="row ${esc(state)}">${dot}<span class="t">${esc(i.text)}</span>${i.value ? `<span class="v">${esc(i.value)}</span>` : ''}</div>`;
    }).join('');
    const sparky = (w.items || []).some(i => Array.isArray(i.points) && i.points.length > 1);
    html += `<div class="rows${sparky ? ' sparks' : ''}${w.dense ? ' dense' : ''}" style="left:${L.x}px;top:${R.top}px;width:${L.w}px">${rows}</div>`;
  }
  el.innerHTML = html;
  el.classList.add('show');
}

// ---------- widget rotation: every widget, full screen, in turn ----------
// "Rotate through the widgets": each live widget takes the whole glass for BIG_ROT_S seconds,
// then the next arrives with its own build (frame.js ticks the sweep once a second). The order
// is stable — live sender widgets sorted by id, then the calendar when something is coming up.
// Notes, the week board and the video keep their own full-screen views, so they stay out of the
// rotation. Dismissed like any full-screen view; when nothing is live left, the view closes.
const BIG_ROT_S = 8;
let bigRotOn = false, bigRot = {id: null, i: -1, at: 0};
function bigRotateIds(now){
  // a hidden widget stays hidden: naming one is a request for it, naming all is not (the debug
  // widget is live always and hidden by default; the page drops the axon activity feed too)
  const ids = externalWidgets.filter(w => w.expires_ms > now && (w.source !== 'axon' || w.id !== 'activity'))
    .filter(w => !widgetPreferences[`sender/${w.source}/${w.id}`]?.hidden)
    .map(w => `sender/${w.source}/${w.id}`).sort();
  if (!widgetPreferences['local/agenda']?.hidden
    && agendaLive.some(e => (e.end_ms || e.start_ms) > now)) ids.push('local/agenda');
  return ids;
}
function bigRotateNext(ids, prev, now){
  // one pure step of the sweep: hold the shown widget until its seconds are up, then move to
  // the next; a widget that expired mid-turn yields its own place to whoever slid into it
  if (!ids.length) return {id: null, i: -1, at: now};
  const k = ids.indexOf(prev.id);
  if (k >= 0 && now - prev.at < BIG_ROT_S * 1000) return {id: prev.id, i: k, at: prev.at};
  // start before the first (-1); an expired widget keeps its place by standing one before it
  const from = k >= 0 ? k : (prev.id ? prev.i - 1 : -1);
  const i = ((from + 1) % ids.length + ids.length) % ids.length;
  return {id: ids[i], i, at: now};
}

// where a full-screen list's rows go, and how tall each one is. Plain rows are 48 from 280; a row
// with a picture of its own gets 96 (the picture is the reason), and one carrying only its caps
// lines 84, since a caps line over the words and one under the number each need their height. Rows
// stack without a gap (see pixels.css), so a row takes exactly its height; the words are laid out
// by the sheet and the graphs are drawn from here, so both ask this one question.
function bigRows(w, L){
  const items = w.items || [];
  const art = items.some(i => i.art), lines = !art && items.some(i => i.kicker || i.sub);
  const pitch = art ? 96 : lines ? 84 : 48;
  const top = (pitch === 48 ? (w.dense ? L.head + 40 : 280) : L.head + 48) + (w.kind === 'list' && w.detail ? 30 : 0);
  // as far down the glass as a row may reach; the pill sits at the top, so the bottom is open
  return {art, pitch, step: pitch, top, fit: Math.max(1, Math.floor((924 - top) / pitch))};
}

// ---------- notes: every note, full screen ----------
// "Show my notes": the whole inbox in large crisp type, most important first. The type shrinks
// (to three-quarters) before anything pages; only then does it scroll a screenful at a time.
// Each note gets a particle mark in its sender's color beside its sender line (build('notes')).
const NOTES_TOP = 132, NOTES_BOTTOM = 960 - 96;
// a note's body: paragraphs as they came, and "- " / "• " / "* " lines as a list whose wrapped
// lines hang under the text, not the bullet (Hermes' digest is all bullets)
function noteBody(body){
  if (!body) return '';
  const out = []; let items = [];
  const flush = () => { if (items.length){ out.push(`<ul>${items.map(i => `<li>${esc(i)}</li>`).join('')}</ul>`); items = []; } };
  for (const line of String(body).split(/\r?\n/)){
    const m = /^\s*[-\u2022*]\s+(.*)$/.exec(line);
    if (m) items.push(m[1]);
    else { flush(); if (line.trim()) out.push(`<p>${esc(line)}</p>`); }
  }
  flush();
  return out.join('');
}
let notesPage = 0, notesPages = 1, notesMarks = [];
function renderNotes(){
  const el = document.getElementById('notes');
  if (cur !== 'notes'){ el.classList.remove('show'); notesPage = 0; return; }
  const CW = Math.max(64, Math.round(960 * aspect)), now = Date.now();
  const notes = notesLive.filter(n => !n.expires_ms || n.expires_ms > now);
  const x = WX + 34, w = CW - WX * 2 - 34, top = NOTES_TOP + 52, h = NOTES_BOTTOM - top;
  const level = {urgent: 'URGENT', notice: '', info: ''};
  el.style.fontFamily = FACE;
  el.innerHTML = `<div class="head" style="top:${NOTES_TOP}px">${notes.length ? `NOTES \u00B7 ${notes.length}` : 'NO NOTES'}</div>` +
    `<div class="area" style="left:${x}px;top:${top}px;width:${w}px;height:${h}px"><div class="list">` +
    notes.map(n => `<div class="note ${esc(n.level)}"><div class="from">${esc(n.from)}${level[n.level] ? ' \u00B7 ' + level[n.level] : ''}</div>` +
      `<h2>${esc(n.title)}</h2>${n.art ? `<img class="pic" src="${esc(n.art)}" alt="">` : ''}${noteBody(n.body)}</div>`).join('') + '</div></div>' +
    `<div class="foot" style="top:${NOTES_BOTTOM + 30}px"></div>`;
  const area = el.querySelector('.area'), list = el.querySelector('.list');
  // shrink to fit, a step at a time
  let scale = 1;
  el.style.setProperty('--s', scale);
  while (list.scrollHeight > h && scale > 0.76){ scale -= 0.04; el.style.setProperty('--s', scale.toFixed(2)); }
  // each page scrolls a screen less 40 px (a line of overlap for context), so count by that step
  const step = h - 40;
  notesPages = list.scrollHeight <= h ? 1 : 1 + Math.ceil((list.scrollHeight - h) / step);
  notesPage %= notesPages;
  area.classList.toggle('paged', notesPages > 1);
  list.style.transform = `translateY(${-notesPage * step}px)`;
  const wake = titleCase(abilities.wake || 'mirror');
  el.querySelector('.foot').textContent = (notesPages > 1 ? `${notesPage + 1} / ${notesPages}  \u00B7  ` : '') +
    (notes.length ? `\u201C${wake}, got it\u201D clears the top one \u00B7 \u201CClose\u201D` : '');
  // where each visible note's mark goes, in text-canvas pixels
  notesMarks = [...list.children].map((c, k) => ({note: notes[k], y: top + c.offsetTop - notesPage * step + 11 * scale}))
    .filter(m => m.y > top - 4 && m.y < top + h - 10).map(m => ({...m, x: WX + 14}));
  el.classList.add('show');
}

// The layer sits on the canvas at the text canvas's scale.
let layerBase = {left: 0, top: 0, s: 1, w: 1, h: 1}, crispSeen = '';
function layerPlace(){
  const r = canvas.getBoundingClientRect(), CH = 960, CW = Math.max(64, Math.round(CH * aspect));
  layerBase = {left: r.left, top: r.top, s: r.height / CH, w: r.width, h: r.height};
  Object.assign(document.getElementById('layer').style, {width: CW + 'px', height: CH + 'px'});
  crispSeen = '';
  crispSync();
}

// The DOM words (help, notes, the big readouts, the captions) can't be warped through
// the swarm's field the way the ink can, but they can share its shiver, its flicker, its
// brightness and its holding off while the swarm is in flight, so they never sit bolt still while
// the picture they are spelled out of moves. A scene they have just arrived in fades in on its own
// CSS timing, which is about the sim's own. It writes only when the numbers actually change, which
// is only while something is happening.
function crispSync(){
  const bright = inkBright() * G.flick * INK.a;
  // the particles' whole-frame shiver, in the space the layer is pinned to
  const dx = G.shake[0] * layerBase.w * 0.5, dy = -G.shake[1] * layerBase.h * 0.5;
  const sig = `${Math.round(bright * 400)}|${Math.round(dx * 5)}|${Math.round(dy * 5)}`;
  if (sig === crispSeen) return;
  crispSeen = sig;
  const dim = bright < 0.999, gain = bright > 1.001 ? `brightness(${bright.toFixed(2)})` : 'none';
  const shift = (x, y) => `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
  const layer = document.getElementById('layer');
  layer.style.transform = `${shift(layerBase.left + dx, layerBase.top + dy)} scale(${layerBase.s})`;
  layer.style.opacity = Math.min(1, bright);
  layer.style.filter = gain;
  cc.el.style.transform = shift(dx, dy);
  cc.el.style.filter = dim ? `brightness(${bright.toFixed(2)})` : 'none';
  if (!INK_GL){
    widgetText.style.transform = `translate(calc(-50% + ${dx.toFixed(1)}px), calc(-50% + ${dy.toFixed(1)}px))`;
    widgetText.style.opacity = Math.min(1, bright);
    widgetText.style.filter = gain;
  }
}

// ---------- hints: what to say, in the moment ----------
// A quiet line at the top: how to clear the note that just arrived, how to check a timer, how to
// hear an agent's answer. And now and then on the resting clock, by day, a "try saying...".
let hintT = 0, nextTip = performance.now() + 4 * 60000;
function hint(text, ms = 9000){
  if (cur === 'off' || !text) return;
  const el = document.getElementById('hint');
  el.textContent = text; el.classList.add('show');
  clearTimeout(hintT); hintT = setTimeout(() => el.classList.remove('show'), ms);
}
const say = text => `\u201C${titleCase(abilities.wake || 'mirror')}, ${text}\u201D`;
function ambientTip(now){
  if (now < nextTip) return;
  nextTip = now + (8 + rnd() * 6) * 60000;
  const ex = abilities.examples;
  if (!abilities.tips || Q.get('tips') === '0' || cur !== 'ambient' || night < 0.9 || !ex.length) return;
  const e = ex[(rnd() * ex.length) | 0];
  hint(`Try ${say(e[0].toLowerCase() + e.slice(1))}`, 12000);
}
