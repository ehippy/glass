'use strict';
// Widgets: one model, scheduler, slot budget and renderer; now playing; the dock.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- widgets: one model, scheduler, slot budget and renderer ----------
const WEATHER_LINGER_MS = 15 * 60 * 1000;
let weatherWidgetUntil = 0;
const WX = 26, WY = 64;
const CORNER_NOTE_LINES = 9, CORNER_NOTE_LINE = 28, CORNER_NOTE_FOOT = 32;
const widgetScheduler = new GlassWidgets.Scheduler();
const widgetState = {slots: new Map(), renderedText:new Map()};
let widgetRotations = [], widgetCatalog = [];
function widgetInputs(scene, preset){
  return {
    scene, catalog:widgetCatalog, timers:timersLive, weather:preset && skyNow?.temp != null ? skyNow : weatherWidgetUntil ? weatherNow : null,
    weatherUntil:weatherWidgetUntil, sceneWidgets:preset?.widgets,
    notes:notesLive, external:withGestureRow(scene === 'now_playing' ? externalWidgets.filter(w => w !== nowPlaying()) : externalWidgets), preferences:widgetPreferences,
    sky:skyNow, agenda:agendaLive, network:networkLive,
    video:window.glassVideo && glassVideo.active() ? {aspect:glassVideo.aspect} : null,
  };
}
// the debug widget leads with hand gestures and frame rates (gesture.js)
function withGestureRow(list){
  const rows = typeof gestureDebugRows === 'function' ? gestureDebugRows() : [];
  return rows.length ? list.map(w => w.source === 'glass' && w.id === 'debug' && Array.isArray(w.items)
    ? {...w, items:[...rows, ...w.items]} : w) : list;
}
function activeWidgets(){
  if (cur === 'ghost' || cur === 'widget_layout' || cur === 'weather_week' || cur === 'wiki' || cur === 'picture' || cur === 'widget_catalog') return [];
  const now = Date.now();
  const preset = stage.overlay ? null : stage.preset;
  const chosen = widgetScheduler.select(GlassWidgets.candidates(widgetInputs(cur, preset), now), now, preset ? [] : widgetRotations);
  return holiCenter ? chosen.filter(w => w.slot !== 'center') : chosen;   // a holiday look has the middle for a moment
}
const catalogPanel = document.getElementById('widgetCatalog');
const catalogEntries = catalogPanel.querySelector('.entries');
const catalogReducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
let catalogRows = '', catalogOffset = 0, catalogPauseUntil = 0;
const catalogTemplates = document.getElementById('catalogTemplates');
const catalogHeading = document.getElementById('widgetCatalogTitle');
const catalogHint = catalogPanel.querySelector('.scroll-help');
let showingTemplates = false;

function renderCatalog(){
  const opening = catalogPanel.hidden;
  catalogPanel.hidden = cur !== 'widget_catalog';
  if (catalogPanel.hidden) return;
  if (opening) showingTemplates = false;
  catalogHeading.textContent = showingTemplates ? 'Widget templates' : 'Widgets';
  catalogHint.textContent = showingTemplates
    ? '“Back to widgets” · “Close”'
    : '“Scroll down” · “Scroll up” · “Show widget templates” · “Close”';
  catalogTemplates.hidden = !showingTemplates;
  catalogEntries.hidden = showingTemplates;
  if (showingTemplates){
    if (!catalogTemplates.hasChildNodes()) catalogTemplates.innerHTML = GlassWidgets.widgetTemplates.map(template =>
      `<article class="entry"><h3 class="name">${esc(template.name)}</h3><p class="description">${esc(template.description)}</p><p class="metadata">“${esc(template.example)}”</p></article>`).join('');
  } else {
    const groups = new Map();
    for (const card of GlassWidgets.catalog(widgetInputs('ambient'), Date.now())){
      if (!groups.has(card.category)) groups.set(card.category, []);
      groups.get(card.category).push(card);
    }
    const rows = [...groups].map(([category,cards]) =>
      `<section class="widget-group"><h3>${esc(category)}</h3>${cards.map(card => {
        const metadata = [card.provider === 'Glass' ? '' : card.provider, card.status, card.example && 'Waiting for data'].filter(Boolean).join(' · ');
        return `<article class="entry"><span class="name">${esc(card.name)}</span><p class="metadata">${esc(metadata)}</p>${card.description ? `<p class="description">${esc(card.description)}</p>` : ''}${card.headline ? `<p class="preview">${esc(card.headline)}</p>` : ''}</article>`;
      }).join('')}</section>`).join('');
    if (rows !== catalogRows){
      catalogRows = rows;
      catalogEntries.innerHTML = rows;
    }
  }
  if (opening) moveCatalog('catalog');
}

function moveCatalog(action){
  if (action === 'catalog_templates' || action === 'catalog'){
    const templates = action === 'catalog_templates';
    if (showingTemplates !== templates){
      showingTemplates = templates;
      renderCatalog();
    }
  }
  const direction = action === 'catalog_next' ? 1 : action === 'catalog_previous' ? -1 : 0;
  const entries = showingTemplates ? catalogTemplates : catalogEntries;
  entries.scrollTop = direction ? entries.scrollTop + direction * entries.clientHeight * 0.75 : 0;
  catalogOffset = entries.scrollTop;
  catalogPauseUntil = performance.now() + (direction ? 12000 : 4500);
}

function stepCatalog(now, dt){
  if (catalogPanel.hidden || showingTemplates || catalogReducedMotion.matches || now < catalogPauseUntil) return;
  const limit = catalogEntries.scrollHeight - catalogEntries.clientHeight;
  if (limit <= 0 || catalogEntries.scrollTop >= limit) return;
  catalogOffset = Math.min(limit, Math.max(catalogOffset, catalogEntries.scrollTop) + dt * 21);
  catalogEntries.scrollTop = catalogOffset;
}

function pauseCatalog(){
  catalogPauseUntil = performance.now() + 12000;
  catalogOffset = 0;
}
catalogEntries.addEventListener('wheel', pauseCatalog, {passive:true});
catalogEntries.addEventListener('touchstart', pauseCatalog, {passive:true});
catalogEntries.addEventListener('keydown', pauseCatalog);
let forecastWeek = [], wikiArticle = null, pictureShown = null, pictureKey = '';
// A picture asked for (glassd's picture.rs): only ever one glassd fetched and re-encoded
function renderPicture(){
  const panel = document.getElementById('picture');
  panel.hidden = cur !== 'picture' || !pictureShown || !/^\/art\/[a-f0-9]+\.jpg(?:\?a=[0-9.]+)?$/.test(pictureShown.image);
  if (panel.hidden){ pictureKey = ''; return; }
  const key = JSON.stringify(pictureShown);
  if (key === pictureKey) return;
  pictureKey = key;
  panel.innerHTML = `<img src="${esc(pictureShown.image)}" alt="${esc(pictureShown.caption || '')}">` +
    (pictureShown.caption ? `<div class="caption">${esc(pictureShown.caption)}</div>` : '') +
    (pictureShown.credit ? `<div class="credit">${esc(pictureShown.credit)}</div>` : '');
}
function renderWiki(){
  const panel = document.getElementById('wikiCard');
  panel.hidden = cur !== 'wiki' || !wikiArticle;
  if (panel.hidden) return;
  const article = wikiArticle;
  const image = /^\/art\/[a-f0-9]+\.jpg(?:\?a=[0-9.]+)?$/.test(article.image) ?
    `<img src="${esc(article.image)}" alt="">` : '';
  const facts = (Array.isArray(article.facts) ? article.facts : []).slice(0,6)
    .map(fact => `<dt>${esc(fact.label)}</dt><dd>${esc(fact.value)}</dd>`).join('');
  panel.innerHTML = `<div class="source">Wikipedia</div><h2>${esc(article.title)}</h2><div class="identity">${esc(article.description || '')}</div>
    <div class="lead">${image}<dl class="facts">${facts}</dl></div><p class="excerpt">${esc(article.excerpt || '')}</p>`;
}

function renderWeek(){
  const panel = document.getElementById('weekForecast');
  panel.hidden = cur !== 'weather_week';
  if (panel.hidden) return;
  panel.innerHTML = '<h2>Seven-day forecast</h2>' + (forecastWeek.length ? forecastWeek.map(row => {
    const precip = typeof row.precip === 'number' && row.precip >= 10 ? `<span class="precip">${esc(row.precip)}% precipitation</span>` : '';
    // each day gets its weather icon — the board carries art, not just words
    return `<div class="day"><span class="name">${esc(row.day)}</span><span class="icon">${row.icon ? `<canvas data-icon="${esc(row.icon)}" width="44" height="44"></canvas>` : ''}</span><span class="condition">${esc(row.condition)}${precip}</span><span class="temp">${esc(row.hi)}° <span class="low">${esc(row.lo)}°</span></span></div>`;
  }).join('') : '<p>Forecast unavailable</p>');
  // the glyph is a cached 128px canvas; trim its bounds to a square so it centers in the cell
  panel.querySelectorAll('canvas[data-icon]').forEach(cv => {
    const glyph = weatherGlyph(cv.dataset.icon);
    if (!glyph) return;
    const side = Math.max(glyph.width, glyph.height), g = cv.getContext('2d');
    g.clearRect(0, 0, 44, 44);
    g.drawImage(glyph.canvas, glyph.left, glyph.top, glyph.width, glyph.height,
                (44 - 44 * glyph.width / side) / 2, (44 - 44 * glyph.height / side) / 2,
                44 * glyph.width / side, 44 * glyph.height / side);
  });
}
const layoutScheduler = new GlassWidgets.Scheduler();
let lastLayout = '', lastSlotMapSecond = -1;
function renderSlotMap(){
  const panel = document.getElementById('slotMap');
  panel.hidden = cur !== 'widget_layout';
  if (panel.hidden) return;
  const now = Date.now();
  const widgets = layoutScheduler.select(GlassWidgets.candidates(widgetInputs('ambient'), now), now, widgetRotations);
  const cells = GlassWidgets.layoutSlots(widgets, widgetCatalog).map(slot => ({...slot, geo:widgetGeometry(slot.slot)}));
  const key = JSON.stringify(cells);
  if (key === lastLayout) return;
  lastLayout = key;
  panel.innerHTML = '<div class="frame"></div><div class="heading">Widget layout<small>Resting view</small></div>' + cells.map(({slot,label,shared,geo}) => {
    const x = geo.right ? geo.x - geo.width : geo.x;
    const rect = `left:${x}px;top:${geo.y - (geo.shelf ? 0 : 28)}px;width:${geo.width}px;height:${geo.shelf ? geo.height : 90}px`;
    return `<div class="cell${label ? '' : ' empty'}" style="${rect}"><span class="slot">${slot.replace('-', ' ')}</span><span class="occupant">${label ? esc(label) + (shared ? ' · full shelf' : '') : 'Empty'}</span></div>`;
  }).join('');
}
function widgetGeometry(slot){
  const tc = textCanvas();
  // the center: double the shelf's height, across the glass, between the top corners and the shelf
  if (slot === 'center') return {shelf:true, center:true, x:WX, y:Math.round(tc.CH * 0.165),
    width:tc.CW - WX * 2, height:Math.round(tc.CH * 0.415), right:false, align:'left'};
  if (slot.startsWith('shelf')){
    // a band across the lower screen, under the resting clock and above the bottom corners. It stops
    // short of a bottom corner's tall box (a gauge case grows up from the corner's baseline): a full
    // shelf's last rows used to fall among the readings under it, 2026-12-11 (the TODAY list ran
    // through Glass health).
    const gap = 20, full = slot === 'shelf', width = full ? tc.CW - WX * 2 : (tc.CW - WX * 2 - gap) / 2;
    const y = Math.round(tc.CH * 0.60);
    return {shelf:true, x:slot === 'shelf-right' ? WX + width + gap : WX, y, width,
      height:Math.min(Math.round(tc.CH * 0.25), tc.CH - y - (WY + 28) - (CORNER_GAUGE_H - 34) - 8),
      right:false, align:'left'};
  }
  const right = slot.endsWith('right'), bottom = slot.startsWith('bottom');
  return {right, x:right ? tc.CW - WX : WX, y:bottom ? tc.CH - WY - 28 : WY,
    width:Math.max(40, tc.CW / 2 - WX * 1.5), align:right ? 'right' : 'left'};
}
const widgetText = document.createElement('canvas');
widgetText.id = 'widgetText';
widgetText.setAttribute('aria-hidden','true');
// By default this canvas never shows in the page: it goes up as a texture and is drawn last, inside
// the picture (see uploadInk and the ink pass in the frame loop); ?ink=0 pins it over the canvas the
// old way, for comparison.
if (!INK_GL) document.body.appendChild(widgetText);
let inkCount = 0;
const widgetInk = widgetText.getContext('2d');
const weatherGlyphs = new Map();
// a weather icon, or else a Bootstrap icon by name; null until the sprite has it
function weatherGlyph(kind){
  if(weatherGlyphs.has(kind)) return weatherGlyphs.get(kind);
  const weather=WEATHER_ICONS.includes(kind);
  if(!weather && !hasIcon(kind)) return null;
  const canvas=document.createElement('canvas');canvas.width=canvas.height=128;
  const g=canvas.getContext('2d');
  if(weather) drawWeatherIcon(g,kind,64,64,100); else { g.fillStyle='#fff'; drawIcon(g,kind,64,64,100); }
  const data=g.getImageData(0,0,128,128).data;
  let left=128,top=128,right=0,bottom=0;
  for(let y=0;y<128;y++) for(let x=0;x<128;x++){
    const i=(y*128+x)*4;
    if(data[i+3]>64 && data[i]+data[i+1]+data[i+2]>192){left=Math.min(left,x);top=Math.min(top,y);right=Math.max(right,x);bottom=Math.max(bottom,y);}
  }
  const glyph={canvas,left,top,width:Math.max(1,right-left+1),height:Math.max(1,bottom-top+1)};
  weatherGlyphs.set(kind,glyph);return glyph;
}
function widgetValueLayout(g,w,geo){
  const glyph=w.data.icon ? weatherGlyph(w.data.icon) : null;
  const iconHeight=WEATHER_ICONS.includes(w.data.icon) ? 54 : 42, iconWidth=glyph ? glyph.width/glyph.height*iconHeight : 0;
  const reserve=glyph ? iconWidth+12 : 0;
  const available=geo.width-reserve;
  const x=geo.x+(!geo.right ? reserve : 0);
  const value=fitText(g,String(w.data.value),'value',available,true);
  const widths=[...value].map(c=>g.measureText(/[0-9]/.test(c) ? '0' : c).width);
  const textWidth=widths.reduce((a,b)=>a+b,0);
  return {x,value,widths,available,glyph,iconWidth,iconHeight,iconX:geo.right ? x-textWidth-12-iconWidth/2 : geo.x+iconWidth/2,iconY:geo.y+9};
}
// Shelf widgets: a box with a caps label on top and the kind's own layout.
const BOX_KINDS = ['list', 'checklist', 'progress', 'trend', 'meter', 'now_playing', 'forecast', 'story', 'gauges', 'gallery'];
function widgetBox(geo){
  const w = geo.width, h = geo.height || 200;
  return {x:geo.x, y:geo.y, w, h};
}
const boxRowY = (b, k) => b.y + 56 + k * 34;
// how many 34-px rows a box holds: the last one keeps its tails inside the box's bottom edge
const boxRowFit = b => Math.max(1, Math.floor((b.h - 68) / 34) + 1);
// A list's rows are 34 px. A row that carries a kicker over its words, or a picture beside them,
// needs 48: the caps line and the tile each take a part of the row's own height. A detail line
// under the label costs the rows a quarter of one. Where a row's words sit, and how many fit.
const LIST_ROW = 34, LIST_TALL = 48, LIST_DETAIL = 8, LIST_TILE = 36;
function listRows(b, d){
  const items = d.items || [];
  const tall = !d.dense && items.some(it => it.kicker || it.sub || it.art);
  const off = d.detail ? LIST_DETAIL : 0, rowH = tall ? LIST_TALL : LIST_ROW;
  // a plain row keeps 12 px under its baseline (the tails of its letters); a board row keeps as
  // much as its picture hangs below it, which is more
  const below = tall ? LIST_TILE - 12 : 12;
  return {tall, rowH, fit: tall ? Math.max(1, Math.floor((b.h - 56 - below - off) / rowH) + 1) : boxRowFit(b),
    y: k => b.y + 56 + off + k * rowH};
}
// The tile a row's picture takes at the left of the box, and what is left of the box for its words.
// A row with a picture and no room for a graph keeps the picture: a shelf row carries one job, and
// a sparkline is the one a number can stand in for.
function listBox(b, d){
  const tile = !(d.items || []).some(it => it.art) || d.dense ? 0 : LIST_TILE;
  const gap = tile ? 14 : 0;
  // A box that narrows takes a row's lines away in the order they matter least: the bars go first (a
  // number stands in for them), then the caption under the number. The words, and the line over them
  // saying whose row it is, are the reason the row exists, so they are the last thing left.
  return {tile, x: b.x + tile + gap, w: b.w - tile - gap, spark: tile ? b.w >= 380 : true, caps: b.w >= 300};
}
// Where a row's own history goes, and what its words and its number each get. A plain row keeps the
// band a list has always had; a board row's moves right, because its words — a session's own
// sentence rather than a name — are why the row is there, and a week of bars needs only so much.
// Both the swarm and the ink ask this one question, so the graph and the words never overlap.
function rowSpark(box, tall){
  const [from, to] = tall ? [0.52, 0.7] : [SPARK.from, SPARK.to];
  return {x0: box.x + box.w * from, x1: box.x + box.w * to, words: box.w * from - 8, number: box.w * (1 - to) - 8};
}
// A dense list (the debug widget): small type, each row wrapped to the lines it needs (three at
// most), as many rows as the box holds. Where each row goes, for its words and its mark alike.
const DENSE = {top:38, size:13, value:11, line:16, gap:5, indent:13, mark:3.2};
function denseRows(g, b, items){
  const out = [];
  let y = b.y + DENSE.top;
  items.forEach((it, k) => {
    if (out.length < k) return;
    type(g, 'detail', DENSE.value);
    const v = it.value ? String(it.value) : '', room = b.w - DENSE.indent - (v ? g.measureText(v).width + 10 : 0);
    type(g, 'body', DENSE.size);
    let lines = GlassWidgets.wrapText(String(it.text), room, t => g.measureText(t).width);
    if (lines.length > 3){
      let last = lines.slice(2).join(' ');
      while (last.length && g.measureText(last + '\u2026').width > room) last = last.slice(0, -1);
      lines = [lines[0], lines[1], last.trimEnd() + '\u2026'];
    }
    if (!lines.length) lines = [''];
    const h = lines.length * DENSE.line;
    if (out.length && y + h - DENSE.line / 2 > b.y + b.h) return;
    out.push({k, it, y, lines, v});
    y += h + DENSE.gap;
  });
  return out;
}
// Ring gauges: across the whole shelf, a ring each with its label and sparkline under it; on half,
// two by two, each ring with its label and sparkline beside it. A ring opens at the bottom.
const GAUGE_ARC = {a0: Math.PI * 0.75, sweep: Math.PI * 1.5};
// Gauges in a corner: a short box at the corner's edge, growing down from a top corner and up
// from a bottom one, its sparklines two by two (see gaugeCells). With the other corner of its row empty
// (w.wide, see rowFree) it takes the whole row, spaced across it.
const CORNER_GAUGE_H = 118;
function gaugeBox(w, geo){
  if (w.kind !== 'gauges' || geo.shelf) return widgetBox(geo);
  const tc = textCanvas(), bottom = geo.y > tc.CH / 2, width = w.wide ? tc.CW - WX * 2 : geo.width;
  return {x: geo.right ? geo.x - width : geo.x, y: bottom ? geo.y - CORNER_GAUGE_H + 34 : geo.y - 12, w: width, h: CORNER_GAUGE_H,
    mini: !w.wide, row: !!w.wide};
}
function gaugeCells(b, n){
  if (b.mini || b.row){
    // a lone corner is too narrow for four across: two by two, each the reading with its sparkline
    // beside it and the label under both
    if (b.mini){
      const cols = Math.min(2, n), cw = b.w / cols;
      return Array.from({length:n}, (_, k) => {
        const x = b.x + (k % cols) * cw, top = b.y + 38 + Math.floor(k / cols) * 40;
        return {mini:true, align:'left', spark:{x0:x + 52, x1:x + cw - 14, y:top, h:16}, value:[x, top + 8], label:[x, top + 26]};
      });
    }
    // across a whole row: each gauge's sparkline, its reading under it, then its label
    const cw = b.w / n;
    return Array.from({length:n}, (_, k) => {
      const cx = b.x + cw * (k + 0.5), half = Math.min(cw * 0.36, 70);
      return {mini:true, cx, spark:{x0:cx - half, x1:cx + half, y:b.y + 36, h:20}, value:[cx, b.y + 70], label:[cx, b.y + 86]};
    });
  }
  const wide = b.w >= 380, cols = wide ? n : Math.min(2, n), rows = Math.ceil(n / cols);
  const top = b.y + 30, ch = (b.h - 30) / rows, cw = b.w / cols;
  return Array.from({length:n}, (_, k) => {
    const x = b.x + (k % cols) * cw, y = top + Math.floor(k / cols) * ch;
    if (wide){
      const R = Math.min(cw * 0.33, 44), cx = x + cw / 2, cy = y + R + 8;
      return {wide, cx, cy, R, label:[cx, cy + R + 14], spark:{x0:cx - cw * 0.34, x1:cx + cw * 0.34, y:cy + R + 44, h:20}};
    }
    const R = Math.min(ch * 0.34, 32), cx = x + R + 4, cy = y + ch / 2;
    return {wide, cx, cy, R, label:[cx + R + 12, cy - 14], spark:{x0:cx + R + 12, x1:x + cw - 12, y:cy + 12, h:16}};
  });
}
const gaugeTint = g => g.state === 'error' ? PAL.error : g.state === 'warn' ? PAL.hermes : PAL.white;
const gaugeInk = g => g.state === 'error' ? '#ff6b6b' : g.state === 'warn' ? '#f0be28' : '#f5f5f5';
// A news story on the shelf. With the whole shelf: its picture on the left, the headline and its
// summary beside it. With half: the picture as a band across the top, the headline under it.
function storyLayout(b, d){
  const wide = b.w >= 380, top = b.y + 30;
  let pic = null;
  if (d.art){
    const a = artAspect(d.art);
    if (wide){ const w = Math.round(b.w * 0.46); pic = {x:b.x, y:top, w, h:Math.round(Math.min(b.h - 30, w / a))}; }
    else pic = {x:b.x, y:top, w:b.w, h:Math.round(Math.min(96, b.w / a))};
  }
  const side = wide && pic;
  return {pic, wide,
    x: side ? b.x + pic.w + 18 : b.x, w: side ? b.w - pic.w - 18 : b.w,
    y: pic && !side ? pic.y + pic.h + 20 : top + 12,
    bottom: b.y + b.h + 6,
    size: wide ? 27 : 22};
}
// A gallery on the shelf or in the center: its caption on top, then the picture, whole, as big as
// the box allows at its shape and centered across it, with its own line under it.
function galleryLayout(b, d){
  const a = artAspect(d.art), top = b.y + 30, bottom = b.y + b.h - (d.caption ? 34 : 4);
  const h = Math.max(40, bottom - top), w = Math.round(Math.min(b.w, h * a)), ph = Math.round(w / a);
  const pic = d.art ? {x:Math.round(b.x + (b.w - w) / 2), y:Math.round(top + (h - ph) / 2), w, h:ph} : null;
  return {pic, captionY:b.y + b.h - 8};
}
// A note with a picture (an agent's screenshot) across the shelf: the picture on the left, as tall
// as the box less its sender line, and the words beside it.
function noteLayout(b, d){
  if (!d.art) return {pic:null, x:b.x, w:b.w};
  const a = artAspect(d.art), h0 = b.h - 34, w = Math.round(Math.min(b.w * 0.5, h0 * a)), h = Math.round(Math.min(h0, w / a));
  return {pic:{x:b.x, y:b.y + 4, w, h}, x:b.x + w + 18, w:b.w - w - 18};
}
// Now playing on the shelf. With room beside it, the cover takes the box's full height under the
// caption, and the title, artist and the room's waveform stand beside it; on a half shelf too
// narrow for that, the cover as large as fits over the title and artist, the waveform beside it.
// (The cover used to sit at 92 px over the words, half the height it had, 2026-12-04.)
function npLayout(b, d){
  const top = b.y + 28, full = b.y + b.h - top;
  if (!d.art) return {art:null, text:{x:b.x, y:b.y + 50, w:b.w, lines:2}, wave:{x0:b.x, x1:b.x + b.w, y:b.y + b.h - 40}};
  const a = artAspect(d.art), side = Math.round(Math.min(full * Math.max(1, a), b.w * 0.5));
  if (b.w - side - 20 >= 170){
    const s = Math.round(side / Math.max(1, a)), x = b.x + side + 20;
    return {art:{x:b.x, y:top, s, w:side}, text:{x, y:top + 22, w:b.x + b.w - x, lines:3},
      wave:{x0:x, x1:b.x + b.w, y:top + s - 26}};
  }
  const s = Math.max(48, Math.min(b.w, full - 64)), w = Math.min(b.w, Math.round(s * Math.max(1, a)));
  const x0 = b.x + w + 16;
  return {art:{x:b.x, y:top, s, w}, text:{x:b.x, y:top + s + 22, w:b.w, lines:1},
    wave:x0 + 40 <= b.x + b.w ? {x0, x1:b.x + b.w, y:top + s / 2} : {x0:b.x, x1:b.x + b.w, y:b.y + b.h - 6}};
}
// how many pages each plain list took when last drawn (see paintBox), so a paged one redraws on time
const listPages = new Map(), LIST_PAGE_MS = 14000;
const forecastCols = (b, hours) => Math.min(hours.length, Math.max(2, Math.floor(b.w / 69)));
function meterArc(b){
  const r = Math.min(b.h * 0.36, b.w * 0.34);
  return {cx:b.x + b.w / 2, cy:b.y + b.h * 0.60, r, a0:Math.PI * 0.80, sweep:Math.PI * 1.40};
}
function trendPath(b, pts){
  const lo = Math.min(...pts), hi = Math.max(...pts), span = hi - lo || 1, top = b.y + 76, bottom = b.y + b.h - 16;
  return pts.map((p, k) => [b.x + k / (pts.length - 1) * b.w, bottom - (p - lo) / span * (bottom - top)]);
}
// what a box widget's particles show; when only its text changes (a timer list ticking) they hold still
// for measuring words only: one small canvas, not a 540x960 one each time
const measureG = document.createElement('canvas').getContext('2d');
function boxKey(w, geo){
  const d = w.data;
  // a dense list's marks sit beside the rows that have a state, so they move only when those rows
  // do: a row's words changing (the debug widget's live rows, every second) re-marks nothing
  if (w.kind === 'list' && d.dense && geo)
    return denseRows(measureG, gaugeBox(w, geo), d.items).filter(r => r.it.state).map(r => [r.y, r.it.state, r.it.source]);
  if (w.kind === 'list'){
    // what the swarm draws moves with the rows' marks, their graphs and the room those two need:
    // a kicker, a second line or a tile changes every row's height and where it starts
    const tall = !d.dense && d.items.some(i => i.kicker || i.sub || i.art), tile = !d.dense && d.items.some(i => i.art);
    return [d.style || '', !!d.detail, tall, tile,
      d.items.map(i => [i.state, i.source, i.points, !!i.kicker, !!i.sub, !!i.art, d.dense ? i.text : null])];
  }
  if (w.kind === 'checklist') return d.items.map(i => i.ok);
  if (w.kind === 'progress') return Math.round(d.percent);
  if (w.kind === 'trend') return [d.style || '', d.points];
  if (w.kind === 'meter') return [d.value, d.min, d.max];
  if (w.kind === 'forecast') return d.hours.map(h => h.icon);
  if (w.kind === 'gauges') return d.gauges.map(g => [Math.round(g.value), g.state, g.points]);
  if (w.kind === 'now_playing') return [!!d.art, artAspect(d.art)];     // the waveform's place
  return null;
}
const markFor = state => state === 'error' || state === 'warn' ? 'error' : state === 'ok' || state === 'running' ? 'running' : 'idle';
// particles for a box widget: status marks, a bar, an arc, a line, weather icons. Returns where they end.
// A row's sparkline: its recent history, between its label and its number. x0..x1 across, centred
// on y, `h` tall; the last point gets a dot.
const SPARK = {from:0.44, to:0.66, h:16};
function sparkPath(pts, x0, x1, y, h, least = 0){
  // `least`: the smallest range drawn full height, so a flat reading's wobble stays flat
  const top = Math.max(...pts), bottom = Math.min(...pts), span = Math.max(top - bottom, least) || 1, lo = (top + bottom) / 2 - span / 2;
  return pts.map((p, k) => [x0 + k / (pts.length - 1) * (x1 - x0), y + h / 2 - (p - lo) / span * h]);
}
function strokeSpark(g, path, width = 2, dot = 3){
  g.lineWidth = width; g.beginPath(); path.forEach(([x, y], k) => k ? g.lineTo(x, y) : g.moveTo(x, y)); g.stroke();
  const [lx, ly] = path[path.length - 1]; g.beginPath(); g.arc(lx, ly, dot, 0, Math.PI * 2); g.fill();
}
// A row's history as bars off one baseline: how a volume reads. A flat week is a flat line, which
// looks like the series ended; a week of nothing shows as nothing standing up off the baseline.
function strokeBars(g, pts, x0, x1, y, h){
  const lo = Math.min(0, ...pts), span = Math.max(Math.max(...pts) - lo, 1), base = y + h / 2;
  const slot = (x1 - x0) / pts.length, bw = Math.max(1.6, Math.min(6, slot * 0.55));
  pts.forEach((p, k) => {
    const up = (p - lo) / span * h, cx = x0 + slot * (k + 0.5);
    g.fillRect(cx - bw / 2, base - Math.max(1.2, up), bw, Math.max(1.2, up));
  });
}
// A row's history, in whichever of the two its widget asked for.
function strokeSeries(g, d, pts, x0, x1, y, h, width = 2, dot = 3){
  if (d && d.style === 'bars') strokeBars(g, pts, x0, x1, y, h);
  else strokeSpark(g, sparkPath(pts, x0, x1, y, h), width, dot);
}
function boxParticles(w, geo, i0, i1){
  const b = gaugeBox(w, geo), d = w.data, n = i1 - i0;
  // one scratch canvas for all its marks and gauges, blacked out between them
  let tc = null;
  const region = padded(b);
  const draw = (fn, a, z, color = PAL.white) => {
    if (tc){ tc.g.save(); tc.g.fillStyle = '#000'; tc.g.fillRect(region.x, region.y, region.w, region.h); tc.g.restore(); }
    else tc = textCanvas();
    tc.g.save(); tc.g.lineCap = 'round'; tc.g.lineJoin = 'round';
    // the box's marks and lines stop at its edge too, as its words do
    tc.g.beginPath(); tc.g.rect(region.x, region.y, region.w, region.h); tc.g.clip();
    fn(tc.g); tc.g.restore();
    fillFrom(a, z, harvest(tc, region), tc, 0.001); tint(a, z, color);
  };
  if (w.kind === 'list' && d.dense){
    const rows = denseRows(measureG, b, d.items).filter(r => r.it.state);
    const per = Math.min(90, Math.floor(n / Math.max(1, rows.length)));
    rows.forEach((r, j) => draw(g => drawAgentMark(g, markFor(r.it.state), b.x + 5, r.y, DENSE.mark), i0 + j * per, i0 + (j + 1) * per,
      markFor(r.it.state) === 'error' ? PAL.error : PAL.white));
    return i0 + per * rows.length;
  }
  if (w.kind === 'list' || w.kind === 'checklist'){
    // rows the box holds, and only those: nothing of a fuller list goes outside the container
    const rows = listRows(b, d), box = listBox(b, d), shown = d.items.slice(0, rows.fit);
    const sparks = box.spark ? shown.filter(it => Array.isArray(it.points) && it.points.length > 1).length : 0;
    // marks get a slice each; rows with history share what's left for their graphs
    const per = Math.min(sparks ? 90 : 160, Math.floor(n / Math.max(1, shown.length + sparks * 2)));
    shown.forEach((it, k) => {
      const check = w.kind === 'checklist';
      if (!check && !it.state && !it.source) return;     // no status, no mark (a readout's row)
      const y = rows.y(k) - (rows.tall ? 16 : 0), x = box.x + (box.tile ? 0 : 8);
      const state = check ? (it.ok ? 'running' : 'error') : markFor(it.state);
      const color = check ? (it.ok ? PAL.white : PAL.error) : it.source ? agentColor(it.source, it.state || 'running') : state === 'error' ? PAL.error : PAL.white;
      draw(g => it.source && !check ? drawAgentGlyph(g, it.source, it.state || 'running', x, y, 5) : drawAgentMark(g, state, x, y, 5), i0 + k * per, i0 + (k + 1) * per, color);
    });
    let at = i0 + per * d.items.length;
    if (sparks){
      const each = Math.floor((i1 - at) / sparks);
      d.items.slice(0, rows.fit).forEach((it, k) => {
        if (!(Array.isArray(it.points) && it.points.length > 1)) return;
        const s = rowSpark(box, rows.tall), y = rows.y(k) - (rows.tall ? 11 : 0);
        draw(g => strokeSeries(g, d, it.points, s.x0, s.x1, y, SPARK.h), at, at + each);
        at += each;
      });
    }
    return at;
  }
  if (w.kind === 'progress'){
    const y = b.y + b.h - 44;
    draw(g => { g.lineWidth = 8; g.beginPath(); g.moveTo(b.x, y); g.lineTo(b.x + Math.max(3, b.w * d.percent / 100), y); g.stroke(); }, i0, i1);
    return i1;
  }
  if (w.kind === 'gauges'){
    // each gauge: its ring filled to the value, then its history
    const cells = gaugeCells(b, d.gauges.length), each = Math.floor(n / d.gauges.length);
    d.gauges.forEach((gv, k) => {
      const c = cells[k], a = i0 + k * each, mid = a + Math.floor(each * 0.62), z = a + each;
      const f = Math.max(0.015, Math.min(1, gv.value / 100)), drawn = Array.isArray(gv.points) && gv.points.length > 1;
      if (c.mini){
        if (drawn){ const path = sparkPath(gv.points, c.spark.x0, c.spark.x1, c.spark.y, c.spark.h, 10); draw(g => strokeSpark(g, path, 2.5, 3), a, z, gaugeTint(gv)); }
        else away(a, z);
        return;
      }
      draw(g => { g.lineWidth = c.wide ? 7 : 5; g.beginPath(); g.arc(c.cx, c.cy, c.R, GAUGE_ARC.a0, GAUGE_ARC.a0 + GAUGE_ARC.sweep * f); g.stroke(); }, a, mid, gaugeTint(gv));
      if (drawn){
        const path = sparkPath(gv.points, c.spark.x0, c.spark.x1, c.spark.y, c.spark.h, 10);
        draw(g => strokeSpark(g, path, 2, 2.5), mid, z, gaugeTint(gv));
      } else away(mid, z);
    });
    return i0 + each * d.gauges.length;
  }
  if (w.kind === 'meter'){
    const m = meterArc(b), f = Math.max(0, Math.min(1, (d.value - d.min) / (d.max - d.min)));
    draw(g => { g.lineWidth = 9; g.beginPath(); g.arc(m.cx, m.cy, m.r, m.a0, m.a0 + m.sweep * Math.max(0.01, f)); g.stroke(); }, i0, i1);
    return i1;
  }
  if (w.kind === 'trend'){
    if (d.style === 'bars'){
      // the same box, filled from its own baseline: bars say how much, a line says how it went
      const lo = Math.min(0, ...d.points), span = Math.max(Math.max(...d.points) - lo, 1);
      const top = b.y + 76, bottom = b.y + b.h - 16, slot = b.w / d.points.length;
      const bw = Math.max(2, Math.min(26, slot * 0.6));
      draw(g => d.points.forEach((p, k) => {
        const up = (p - lo) / span * (bottom - top), x = b.x + slot * (k + 0.5);
        g.fillRect(x - bw / 2, bottom - Math.max(2, up), bw, Math.max(2, up));
      }), i0, i1);
      return i1;
    }
    const path = trendPath(b, d.points), last = path[path.length - 1];
    draw(g => { g.lineWidth = 3; g.beginPath(); path.forEach(([x, y], k) => k ? g.lineTo(x, y) : g.moveTo(x, y)); g.stroke();
      g.beginPath(); g.arc(last[0], last[1], 6, 0, Math.PI * 2); g.fill(); }, i0, i1);
    return i1;
  }
  if (w.kind === 'now_playing'){
    const v = npLayout(b, d).wave;     // a flat line until sound moves it (see stepNowPlaying)
    draw(g => { g.lineWidth = 3; g.beginPath(); g.moveTo(v.x0, v.y); g.lineTo(v.x1, v.y); g.stroke(); }, i0, i1);
    return i1;
  }
  if (w.kind === 'forecast'){
    const cols = forecastCols(b, d.hours), cw = b.w / cols;
    draw(g => d.hours.slice(0, cols).forEach((h, k) => {
      // an icon glassd doesn't send (or a sprite that hasn't loaded it) costs the hour its glyph,
      // not the frame: this draw() is the whole forecast widget
      const glyph = weatherGlyph(h.icon);
      if (!glyph) return;
      const ih = 46, iw = glyph.width / glyph.height * ih;
      g.drawImage(glyph.canvas, glyph.left, glyph.top, glyph.width, glyph.height, b.x + cw * (k + 0.5) - iw / 2, b.y + 84 - ih / 2, iw, ih);
    }), i0, i1);
    return i1;
  }
  return i0;
}
// Two short rows leave enough room for weekday names and readings in a portrait corner.
function forecastCornerBox(geo){
  const h = 80, bottom = geo.y > 480;
  return {x:geo.right ? geo.x - geo.width : geo.x, y:bottom ? geo.y + 30 - h : geo.y - 20,
    w:geo.width, h};
}
function paintForecastCorner(g, geo, days, paint){
  const b = forecastCornerBox(geo), cols = Math.min(4, days.length), cell = b.w / cols;
  type(g, 'caps');
  g.textAlign = geo.align; g.fillStyle = '#b8c7d5';
  paint(days.length === 7 ? '7-DAY HIGHS' : 'DAILY HIGHS', geo.x, b.y + 6);
  days.forEach((day, i) => {
    const x = b.x + cell * (i % cols + 0.5);
    const y = b.y + 24 + Math.floor(i / cols) * 30;
    const label = day.label === 'Today' ? 'Today' : day.label.slice(0, 3);
    g.textAlign = 'center'; g.fillStyle = '#b8c7d5';
    paint(fitText(g, label, 'detail', cell - 4), x, y);
    const value = `${day.temp}°`, glyph = day.icon && weatherGlyph(day.icon);
    const height = 13, width = glyph ? Math.min(17, height * glyph.width / glyph.height) : 0;
    const iconRoom = glyph ? width + 4 : 0;
    let size = 18;
    type(g, 'title', size);
    while (size > 10 && g.measureText(value).width + iconRoom > cell - 4) type(g, 'title', --size);
    const showGlyph = glyph && g.measureText(value).width + iconRoom <= cell - 4;
    const offset = showGlyph ? iconRoom / 2 : 0;
    g.fillStyle = '#f5f5f5';
    paint(value, x + offset, y + 15);
    if (showGlyph) g.drawImage(glyph.canvas, glyph.left, glyph.top, glyph.width, glyph.height,
      x + offset - g.measureText(value).width / 2 - iconRoom, y + 15 - height / 2, width, height);
  });
}
function drawWidget(w, i0, i1, cache){
  const geo = widgetGeometry(w.slot);
  // the video playing in the page: its picture (drawn in the frame loop, see videoRect) with wisps
  // off its top and bottom, colored from it; no words
  if (w.kind === 'video'){
    const key = JSON.stringify([w.slot, w.data.aspect, aspect]);
    if (cache.marks === key) return;
    cache.marks = key; away(i0, i1);
    const CH = 960, CW = Math.max(64, Math.round(CH * aspect)), r = videoBox(w, geo);
    const [cx, cy] = toSim(r.x + r.w / 2, r.y + r.h / 2, CW, CH), hw = r.w / CW * aspect, hh = r.h / CH;
    cache.vrect = [cx, cy, hw, hh];
    wisps(i0, i1, cx, cy, hw, hh, true);
    return;
  }
  if (BOX_KINDS.includes(w.kind) && (geo.shelf || w.kind === 'gauges')){
    const value = boxKey(w, geo), key = JSON.stringify([w.kind, w.slot, value]);
    if (cache.key === key) return;    // only the text changed
    const moved = cache.value !== undefined && JSON.stringify(cache.value) !== JSON.stringify(value);
    cache.key = key; cache.value = value;
    away(i0, i1);
    boxParticles(w, geo, i0, i1);
    // a reading that changed gets a small pluck where it is
    if (moved && ['progress', 'trend', 'meter'].includes(w.kind) && typeof kick === 'function'){
      const b = widgetBox(geo), tc = textCanvas(), [x, y] = toSim(b.x + b.w / 2, b.y + b.h / 2, tc.CW, tc.CH);
      kick(x, y, 0.22, 0.5);
    }
    return;
  }
  if (w.kind === 'forecast_compact'){ away(i0,i1); return; }
  // The swarm supplies a small accent; small typography is drawn sharply above the bloom.
  // A message's accents (its mark, icon, cover room) don't depend on its words, so a list
  // cycling its rows in a corner changes only the crisp text, not the particles.
  const d0 = w.data, marks = JSON.stringify(w.kind === 'message' && w.id !== 'local/notes'
    ? [w.slot, d0.state, d0.source, d0.icon, !!d0.art] : [w.slot, w.kind, d0]);
  if (cache.marks === marks) return;
  cache.marks = marks;
  away(i0,i1);
  const tc = textCanvas();
  const end = Math.min(i1,i0+(w.data.icon ? 1800 : 180));
  if (w.id === 'local/notes') return;
  // what to read back: the corner's band of the glass (all of the row when it has it to itself)
  const band = tc.CH * 0.3, region = {x: w.wide || !geo.right ? 0 : tc.CW / 2, y: w.slot.startsWith('bottom') ? tc.CH - band : 0,
    w: w.wide ? tc.CW : tc.CW / 2, h: band};
  // a progress reading in a corner: a short bar under its label
  if (w.kind === 'stat' && typeof w.data.percent === 'number'){
    const x0 = geo.right ? geo.x - 140 : geo.x, y = geo.y + 52, len = Math.max(3, 140 * w.data.percent / 100);
    tc.g.lineCap = 'round'; tc.g.lineWidth = 5; tc.g.beginPath(); tc.g.moveTo(x0, y); tc.g.lineTo(x0 + len, y); tc.g.stroke();
    fillFrom(i0, Math.min(i1, i0 + 400), harvest(tc, region), tc, 0.001);
    return;
  }
  if (w.kind === 'message' && w.id !== 'local/notes'){
    const at = messageAt(w, geo, w.wide), icon = cornerIcon(w, geo);
    const {captionY} = messageLines(tc.g, w.data.headline, at, geo);
    // an agent's or a note's sender mark; a plain message (a game and its hours) has none
    if (w.data.source) drawAgentGlyph(tc.g,w.data.source,w.data.state,at.right ? at.x-6 : at.x+6,captionY,5);
    if (icon){ tc.g.fillStyle = '#fff'; drawIcon(tc.g, w.data.icon, icon.x, icon.y, icon.s); }
    fillFrom(i0,end,harvest(tc, region),tc,0.001);
    tint(i0,end,agentColor(w.data.source,w.data.state));
  } else if (w.data.icon && weatherGlyph(w.data.icon)){
    const layout=widgetValueLayout(tc.g,w,geo), glyph=layout.glyph;
    tc.g.drawImage(glyph.canvas,glyph.left,glyph.top,glyph.width,glyph.height,
      layout.iconX-layout.iconWidth/2,layout.iconY-layout.iconHeight/2,layout.iconWidth,layout.iconHeight);
    fillFrom(i0,end,harvest(tc, region),tc,0.001);
  }
}
// Where a place's words go, for repainting just that place: a shelf half, the shelf or the center
// is its box; a corner is its band of the glass across the whole row (a lone corner's words take
// the row, and its neighbor is repainted with it).
function textRegion(slot){
  const CH = 960, CW = Math.max(64, Math.round(CH * aspect));
  if (slot.startsWith('shelf') || slot === 'center') return padded(widgetBox(widgetGeometry(slot)), 8);
  // A full corner note can extend past the usual corner reads into the middle of the panel.
  const band = WY + CORNER_NOTE_LINES * CORNER_NOTE_LINE + CORNER_NOTE_FOOT + 12;
  return {x: 0, y: slot.startsWith('bottom') ? CH - band : 0, w: CW, h: band};
}
const meets = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
function drawWidgetText(list, dirty = null){
  const cssW = parseFloat(canvas.style.width), cssH = parseFloat(canvas.style.height);
  // never below the picture's own resolution, and never more than twice it
  const ratio = Math.min(2, Math.max(1, window.devicePixelRatio || 1, DPR));
  const width = Math.round(cssW*ratio), height = Math.round(cssH*ratio);
  widgetText.style.width = canvas.style.width; widgetText.style.height = canvas.style.height;
  if (widgetText.width !== width || widgetText.height !== height){ widgetText.width = width; widgetText.height = height; dirty = null; }
  const g = widgetInk, CH = 960, CW = Math.max(64, Math.round(CH * aspect)), tc = {g: measureG, CW, CH};
  g.setTransform(width/CW,0,0,height/CH,0,0);
  const regions = dirty && dirty.size ? [...dirty].map(textRegion) : null;
  if (dirty && !regions) return;
  g.save();
  if (regions){
    g.beginPath();
    for (const r of regions){ g.rect(r.x, r.y, r.w, r.h); g.clearRect(r.x, r.y, r.w, r.h); }
    g.clip();
  } else {
    g.clearRect(0,0,CW,CH);
    widgetState.renderedText.clear();
  }
  g.textBaseline = 'middle';
  g.shadowColor = '#000'; g.shadowBlur = 3;
  if (typeof jsMark === 'function') jsMark('text setup');
  paintWidgetText(g,tc,list,regions ? w => regions.some(r => meets(r, textRegion(w.slot))) : null);
  g.restore();
  if (typeof jsMark === 'function') jsMark('text paint');
  inkCount = list.length;
  if (INK_GL) uploadInk();
  if (typeof jsMark === 'function') jsMark('text upload');
}
// A note's body as canvas lines: bullets ("- ", "• ", "* ") get a "•" and their wrapped lines
// hang under the text; anything else wraps as it is. Each line: {text, x} (x: its indent).
function noteBodyLines(g, body, width){
  if (!body) return [];
  const out = [], bullet = '\u2022  ', indent = g.measureText(bullet).width;
  for (const line of String(body).split(/\r?\n/)){
    const m = /^\s*[-\u2022*]\s+(.*)$/.exec(line);
    if (!m){ for (const t of GlassWidgets.wrapText(line, width, t => g.measureText(t).width)) if (t) out.push({text:t, x:0}); continue; }
    GlassWidgets.wrapText(m[1], width - indent, t => g.measureText(t).width).forEach((t, k) => out.push(k ? {text:t, x:indent} : {text:bullet + t, x:0}));
  }
  return out;
}
function paintWidgetText(g,tc,list,only=null){
  g.textBaseline = 'middle';
  const fit=(text,role,width)=>fitText(g,text,role,width);
  // No widget's words reach past its own place on the glass: a shelf and the center paint inside
  // their box, a corner inside its band of the row. The outer pass saves and restores around this
  // loop, so the one clip left over by the last widget is unwound there.
  let clipped = false;
  for (const w of list){
    if (clipped){ g.restore(); clipped = false; }    // drop the previous widget's border
    if (only && !only(w)) continue;
    if (w.kind === 'video'){ widgetState.renderedText.set(w.id, []); continue; }
    const border = textRegion(w.slot);
    g.save(); g.beginPath(); g.rect(border.x, border.y, border.w, border.h); g.clip(); clipped = true;
    const rendered=[];widgetState.renderedText.set(w.id,rendered);
    const paint=(text,x,y)=>{g.fillText(text,x,y);rendered.push({text,x,y});};
    const geo = widgetGeometry(w.slot), d = w.data;
    if (geo.shelf || w.kind === 'gauges'){ paintBox(g, w.kind === 'gauges' ? {...w, wide: rowFree(w, list)} : w, geo, paint); continue; }
    if (w.kind === 'forecast_compact'){ paintForecastCorner(g, geo, d.days, paint); continue; }
    if (w.id === 'local/notes'){
      // Use the full row when free, while respecting a neighboring widget's slot.
      const row = w.slot.split('-')[0];
      const beside = list.some(other => other.id !== w.id && other.slot.startsWith(row+'-'));
      const noteWidth = beside ? geo.width : tc.CW - WX*2;
      const x = beside ? (geo.right ? geo.x-noteWidth : geo.x) : WX;
      g.textAlign = 'left';
      type(g,'title');
      const title = GlassWidgets.wrapText(d.headline,noteWidth,t=>g.measureText(t).width);
      type(g,'body');
      const body = noteBodyLines(g, d.body, noteWidth);
      const titleRoom = Math.min(5,title.length), bodyRoom = Math.max(3,CORNER_NOTE_LINES-titleRoom);
      // Very long titles flow through the same pages instead of being cut off.
      const lines = [...title.map(text=>({text,title:true,x:0})),...body.map(l=>({...l,title:false}))];
      const pageSize = titleRoom + bodyRoom, pages = Math.max(1,Math.ceil(lines.length/pageSize));
      const key = JSON.stringify([d.noteId,d.headline,d.body,noteWidth]);
      if (!widgetState.noteReading || widgetState.noteReading.key !== key) widgetState.noteReading = {key,at:Date.now()};
      const page = Math.floor((Date.now()-widgetState.noteReading.at)/14000)%pages;
      const shown = lines.slice(page*pageSize,(page+1)*pageSize);
      const height = shown.length*CORNER_NOTE_LINE+CORNER_NOTE_FOOT;
      const y = row === 'bottom' ? tc.CH-WY-height : WY;
      shown.forEach((line,i)=>{
        type(g,line.title ? 'title' : 'body');
        g.fillStyle = line.title ? '#f5f5f5' : '#d8d8d8';
        paint(line.text,x+line.x,y+i*CORNER_NOTE_LINE);
      });
      type(g,'caps'); g.fillStyle = '#b8b8b8';
      paint(d.caption+(pages>1 ? `  ·  ${page+1}/${pages}` : ''),x,y+shown.length*CORNER_NOTE_LINE+8);
      continue;
    }
    g.textAlign = geo.align; g.fillStyle = '#f5f5f5';
    if (w.kind === 'message'){
      const at = messageAt(w, geo, rowFree(w, list));
      const {lines, top, captionY} = messageLines(g, d.headline, at, geo);
      lines.forEach((line, k) => paint(line, at.x, top + k * 27));
      g.fillStyle = '#b8b8b8';
      const mark = d.source ? 20 : 0;
      const text = fit(d.caption,'caps',at.width-mark);
      paint(text,at.x+(at.right ? -mark : mark),captionY);
    } else {
      // Icon and glyph positions share the exact measured text width.
      const {value,widths,x,available}=widgetValueLayout(g,w,geo);
      let at = geo.right ? x-widths.reduce((a,b)=>a+b,0) : x;
      g.textAlign = 'center';
      [...value].forEach((c,k) => { paint(c,at+widths[k]/2,geo.y); at+=widths[k]; });
      g.textAlign = geo.align; g.fillStyle = '#b8b8b8';
      const label = d.label+(d.more ? ` · +${d.more}` : '');
      paint(fit(label,'detail',available),x,geo.y+29);
    }
  }
  if (clipped) g.restore();   // the last widget's border; the next pass starts clean
}
// A corner message with nothing in the other corner of its row takes the whole row: an agent's
// report reads across the top instead of being squeezed and cut in half the width.
function rowFree(w, list){
  const [row, side] = String(w.slot).split('-');
  if (!['top', 'bottom'].includes(row) || !['left', 'right'].includes(side)) return false;
  const other = `${row}-${side === 'left' ? 'right' : 'left'}`;
  return !list.some(o => o.id !== w.id && o.slot === other);
}
function messageAt(w, geo, wide){
  const at = besideArt(w, geo);
  if (!wide || geo.shelf) return at;
  return {...at, width: at.width + (textCanvas().CW - WX * 2 - geo.width)};
}
// A corner message's headline: wrapped to a second line before anything is cut (an agent's task,
// a note's title), a bottom corner growing upward so it stays on the glass; and where its caption
// (and status mark) go under it.
function messageLines(g, headline, at, geo){
  type(g,'title');
  const wrapped = GlassWidgets.wrapText(String(headline || ''), at.width, t => g.measureText(t).width);
  const lines = wrapped.length > 1 ? [wrapped[0], fitText(g, wrapped.slice(1).join(' '), 'title', at.width)] : [fitText(g, String(headline || ''), 'title', at.width)];
  const top = at.y - (geo.y > textCanvas().CH / 2 ? (lines.length - 1) * 27 : 0);
  return {lines, top, captionY: top + (lines.length - 1) * 27 + 29};
}
// Shelf widgets: a caps label, then the kind's own layout inside its box.
function paintBox(g, w, geo, paint){
  const b = gaugeBox(w, geo), d = w.data;
  const set = (role, color, align = 'left') => { type(g, role); g.fillStyle = color; g.textAlign = align; };
  const caps = text => {
    // the widget's icon before its caption
    const icon = hasIcon(d.icon) && g.fill ? 24 : 0;
    if (icon){ g.save(); g.shadowBlur = 0; g.fillStyle = '#c8c8c8'; drawIcon(g, d.icon, b.x + icon / 2, b.y + 11, icon); g.restore(); }
    set('caps', '#9a9a9a');
    paint(String(text || '').toUpperCase(), b.x + (icon ? icon + 9 : 0), b.y + 12);
  };
  const track = draw => { if (!g.moveTo) return; g.save && g.save(); g.strokeStyle = '#3a3a3a'; g.lineWidth = 2; g.beginPath(); draw(); g.stroke(); g.restore && g.restore(); };
  if (w.kind === 'message'){
    // a note with the shelf's room: title and body wrapped, paged when it's longer than the box
    const L = noteLayout(b, d);
    set('title', '#f5f5f5');
    const title = GlassWidgets.wrapText(d.headline, L.w, t => g.measureText(t).width);
    set('body', '#d8d8d8');
    const body = noteBodyLines(g, d.body, L.w);
    const lines = [...title.map(text => ({text, title:true, x:0})), ...body.map(l => ({...l, title:false}))];
    const pageSize = Math.max(2, Math.floor((b.h - 40) / 28)), pages = Math.max(1, Math.ceil(lines.length / pageSize));
    const key = JSON.stringify([d.noteId, d.headline, d.body, b.w]);
    if (!widgetState.noteReading || widgetState.noteReading.key !== key) widgetState.noteReading = {key, at:Date.now()};
    const page = Math.floor((Date.now() - widgetState.noteReading.at) / 14000) % pages;
    lines.slice(page * pageSize, (page + 1) * pageSize).forEach((line, i) => {
      set(line.title ? 'title' : 'body', line.title ? '#f5f5f5' : '#d8d8d8');
      paint(line.text, L.x + line.x, b.y + 12 + i * 28);
    });
    set('caps', '#b8b8b8');
    paint(d.caption + (pages > 1 ? `  ·  ${page + 1}/${pages}` : ''), b.x, b.y + b.h - 8);
    return;
  }
  if (w.kind === 'gallery'){
    caps(d.label + (d.n > 1 ? `  ·  ${d.k + 1}/${d.n}` : ''));
    if (d.caption){
      set('detail', '#b8b8b8', 'center');
      paint(fitText(g, d.caption, 'detail', b.w), b.x + b.w / 2, galleryLayout(b, d).captionY);
    }
    return;
  }
  if (w.kind === 'forecast'){
    const cols = forecastCols(b, d.hours), cw = b.w / cols;
    d.hours.slice(0, cols).forEach((h, k) => {
      const cx = b.x + cw * (k + 0.5);
      set('detail', '#9a9a9a', 'center'); paint(fitText(g, h.label, 'detail', cw - 6), cx, b.y + 16);
      // a temperature is never cut: past the value role's usual floor if need be
      set('value', '#f5f5f5', 'center');
      let size = TYPE.value.size;
      type(g, 'value', size);
      while (size > 26 && g.measureText(`${h.temp}°`).width > cw - 3) type(g, 'value', --size);
      paint(`${h.temp}°`, cx, b.y + 146);
    });
    return;
  }
  if (w.kind === 'gauges'){
    caps(d.label + (d.detail && !b.mini ? `  \u00B7  ${d.detail}` : ''));
    const cells = gaugeCells(b, d.gauges.length);
    d.gauges.forEach((gv, k) => {
      const c = cells[k];
      // the ring's track, faint, under the particles' fill
      if (!c.mini) track(() => { g.moveTo(c.cx + Math.cos(GAUGE_ARC.a0) * c.R, c.cy + Math.sin(GAUGE_ARC.a0) * c.R); g.arc(c.cx, c.cy, c.R, GAUGE_ARC.a0, GAUGE_ARC.a0 + GAUGE_ARC.sweep); });
      // the fill and the history crisp over their particle glow, so the value reads first
      if (g.moveTo){
        const f = Math.max(0.015, Math.min(1, gv.value / 100));
        g.save(); g.shadowBlur = 0; g.strokeStyle = gaugeInk(gv); g.fillStyle = gaugeInk(gv); g.lineCap = 'round'; g.lineJoin = 'round';
        g.globalAlpha = 0.95; g.lineWidth = c.wide ? 5 : 4;
        if (!c.mini){ g.beginPath(); g.arc(c.cx, c.cy, c.R, GAUGE_ARC.a0, GAUGE_ARC.a0 + GAUGE_ARC.sweep * f); g.stroke(); }
        if (c.spark && Array.isArray(gv.points) && gv.points.length > 1){
          g.globalAlpha = c.mini ? 0.9 : 0.7;
          strokeSpark(g, sparkPath(gv.points, c.spark.x0, c.spark.x1, c.spark.y, c.spark.h, 10), 1.6, 2.4);
        }
        g.restore();
      }
      if (c.mini){
        // the reading under its sparkline, the label under that
        type(g, 'title', 15); g.fillStyle = gaugeInk(gv); g.textAlign = c.align || 'center';
        paint(gv.text, c.value[0], c.value[1]);
        set('caps', gv.state ? gaugeInk(gv) : '#9a9a9a', c.align || 'center');
        paint(String(gv.label).toUpperCase(), c.label[0], c.label[1]);
        return;
      }
      // the reading inside its ring, as large as fits
      let size = c.wide ? 21 : 15;
      type(g, 'title', size);
      while (size > 10 && g.measureText(gv.text).width > c.R * 1.55) type(g, 'title', --size);
      g.fillStyle = gaugeInk(gv); g.textAlign = 'center';
      paint(gv.text, c.cx, c.cy + 1);
      set('caps', gv.state ? gaugeInk(gv) : '#9a9a9a', c.wide ? 'center' : 'left');
      paint(String(gv.label).toUpperCase(), c.label[0], c.label[1]);
    });
    return;
  }
  if (w.kind === 'story'){
    caps(d.label + (d.detail ? `  ·  ${d.detail}` : ''));
    const L = storyLayout(b, d);
    // wrap to `max` lines in the current font, the last cut with an ellipsis
    const lines = (text, max) => {
      const all = GlassWidgets.wrapText(String(text || ''), L.w, t => g.measureText(t).width);
      if (max <= 0) return [];
      if (all.length <= max) return all;
      let last = all.slice(max - 1).join(' ');
      while (last.length && g.measureText(last + '\u2026').width > L.w) last = last.slice(0, -1);
      return [...all.slice(0, max - 1), last.trimEnd() + '\u2026'];
    };
    const lineH = Math.round(L.size * 1.18);
    let y = L.y;
    type(g, 'title', L.size); g.fillStyle = '#f5f5f5'; g.textAlign = 'left';
    const room = n => Math.max(0, Math.floor((L.bottom - y) / n));
    for (const l of lines(d.headline, Math.min(L.wide ? 4 : 3, room(lineH)))){ paint(l, L.x, y); y += lineH; }
    if (d.sub){
      y += 6;
      type(g, 'body', 17); g.fillStyle = '#a8a8a8';
      for (const l of lines(d.sub, room(22))){ paint(l, L.x, y); y += 22; }
    }
    return;
  }
  caps(d.label);
  // what the numbers cover, or how old they are: a read of a feed says which ("last 7 days",
  // "as of 4m ago"), because a board that stopped refreshing looks exactly like a quiet house
  if (d.detail && (w.kind === 'list' || w.kind === 'trend')){
    set('detail', '#7f7f7f');
    paint(String(d.detail).toUpperCase(), b.x, b.y + 30);
  }
  // A list of plain rows (headlines, to-dos): a row too long for its line wraps to a second, and
  // when the rows don't all fit the box it shows them a page at a time (LIST_PAGE_MS each). A row
  // with a kicker, a second line of its own or a picture is not a plain row: it goes to the marked
  // path below, which lays rows out around them.
  if (w.kind === 'list' && !d.items.some(it => it.state || it.source || it.kicker || it.sub || it.art
    || (Array.isArray(it.points) && it.points.length > 1))){
    const rows = d.items.map(it => {
      let room = b.w, v = null;
      if (it.value){
        v = fitText(g, String(it.value), 'detail', b.w * 0.4, true);
        room -= g.measureText(v).width + 14;
      }
      set('body', '#f2f2f2');
      let lines = GlassWidgets.wrapText(String(it.text), room, t => g.measureText(t).width);
      if (lines.length > 2) lines = [lines[0], fitText(g, lines.slice(1).join(' '), 'body', room)];
      if (!lines.length) lines = [''];
      return {v, lines};
    });
    // a row's first line sits ROW below the last row's; its second, LINE below its first. The room
    // stops a row's last line (half a line of ink below its centre) at the box's bottom edge.
    const ROW = 34, LINE = 22, room = b.h - 68, pages = [[]];
    let off = 0;
    for (const r of rows){
      if (pages[pages.length - 1].length && off + LINE * (r.lines.length - 1) > room){ pages.push([]); off = 0; }
      pages[pages.length - 1].push({...r, y: boxRowY(b, 0) + off});
      off += ROW + LINE * (r.lines.length - 1);
    }
    listPages.set(w.id, pages.length);
    for (const r of pages[Math.floor(Date.now() / LIST_PAGE_MS) % pages.length]){
      if (r.v){ set('detail', '#b8b8b8', 'right'); paint(r.v, b.x + b.w, r.y); }
      set('body', '#f2f2f2');
      r.lines.forEach((l, i) => paint(l, b.x, r.y + i * LINE));
    }
    return;
  }
  if (w.kind === 'list' && d.dense){
    for (const r of denseRows(g, b, d.items)){
      if (r.v){ type(g, 'detail', DENSE.value); g.fillStyle = '#9a9a9a'; g.textAlign = 'right'; paint(r.v, b.x + b.w, r.y); }
      type(g, 'body', DENSE.size); g.textAlign = 'left';
      g.fillStyle = r.it.state === 'error' ? '#ff8a8a' : r.it.state === 'warn' ? '#f0d27a' : r.it.state ? '#f2f2f2' : '#bdbdbd';
      r.lines.forEach((l, i) => paint(l, b.x + DENSE.indent, r.y + i * DENSE.line));
    }
    return;
  }
  if (w.kind === 'list' || w.kind === 'checklist'){
    const rows = listRows(b, d), box = listBox(b, d), tall = rows.tall, s = rowSpark(box, tall);
    d.items.slice(0, rows.fit).forEach((it, k) => {
      const y = rows.y(k), word = tall ? y + 10 : y, head = tall ? y - 12 : y;
      let room = box.w - 24;
      if (it.value){
        set('detail', '#b8b8b8', 'right');
        const v = fitText(g, String(it.value), 'detail', s.number, true);
        paint(v, b.x + b.w, head); room -= g.measureText(v).width + 14;
      }
      // what the number counts, or the second one: caps under it and dimmer, so the number stays
      // the thing you read and its meaning the thing you only check when you want it
      if (it.sub && box.caps){
        type(g, 'caps'); g.fillStyle = '#8a8a8a'; g.textAlign = 'right';
        paint(fitText(g, String(it.sub).toUpperCase(), 'caps', s.number, true), b.x + b.w, word);
      }
      // a row's own caps line: who it belongs to, over its words, so the words get a line to
      // themselves instead of spending their first one on a name
      const indent = w.kind === 'checklist' || it.state || it.source ? 24 : 0;
      if (it.kicker){
        type(g, 'caps'); g.fillStyle = '#9a9a9a'; g.textAlign = 'left';
        paint(fitText(g, String(it.kicker).toUpperCase(), 'caps', room, true), box.x + indent, head);
      }
      // done items and idle agents read as background next to what's working
      set('body', (w.kind === 'checklist' && it.ok) || it.state === 'idle' ? '#7c7c7c' : '#f2f2f2');
      // a row without a status mark starts at its box's edge; one with a sparkline keeps left of it
      const sparky = box.spark && Array.isArray(it.points) && it.points.length > 1;
      if (sparky) room = Math.min(room, s.words - indent);
      paint(fitText(g, it.text, 'body', room + 24 - indent), box.x + indent, word);
    });
    return;
  }
  if (w.kind === 'progress'){
    set('value', '#f5f5f5'); paint(`${Math.round(d.percent)}%`, b.x, b.y + 66);
    if (d.detail){ set('detail', '#b8b8b8', 'right'); paint(fitText(g, d.detail, 'detail', b.w * 0.55), b.x + b.w, b.y + 70); }
    const y = b.y + b.h - 44;
    track(() => { g.moveTo(b.x, y); g.lineTo(b.x + b.w, y); });
    return;
  }
  if (w.kind === 'trend'){
    const last = d.points[d.points.length - 1], fmt = v => (Number.isInteger(v) ? String(v) : v.toFixed(1)) + (d.unit || '');
    set('value', '#f5f5f5'); paint(fmt(last), b.x, b.y + 50);
    set('detail', '#9a9a9a', 'right'); paint(`${fmt(Math.min(...d.points))} – ${fmt(Math.max(...d.points))}`, b.x + b.w, b.y + 12);
    return;
  }
  if (w.kind === 'meter'){
    const m = meterArc(b), fmt = v => (Number.isInteger(v) ? String(v) : v.toFixed(1));
    track(() => g.arc(m.cx, m.cy, m.r, m.a0, m.a0 + m.sweep));
    set('value', '#f5f5f5', 'center'); paint(fmt(d.value) + (d.unit || ''), m.cx, m.cy + 4);
    set('detail', '#9a9a9a', 'center');
    paint(fmt(d.min), m.cx + Math.cos(m.a0) * m.r, m.cy + Math.sin(m.a0) * m.r + 20);
    paint(fmt(d.max), m.cx + Math.cos(m.a0 + m.sweep) * m.r, m.cy + Math.sin(m.a0 + m.sweep) * m.r + 20);
    return;
  }
  if (w.kind === 'now_playing'){
    // the cover (see syncArt and npLayout), then the title wrapped to what the box allows and the artist
    const L = npLayout(b, d).text;
    set('title', '#f5f5f5');
    const all = GlassWidgets.wrapText(String(d.title || ''), L.w, t => g.measureText(t).width);
    const title = all.length > L.lines ? [...all.slice(0, L.lines - 1), fitText(g, all.slice(L.lines - 1).join(' '), 'title', L.w)] : all;
    title.forEach((l, i) => paint(l, L.x, L.y + i * 30));
    if (d.artist){ set('body', '#b8b8b8'); paint(fitText(g, d.artist, 'body', L.w), L.x, L.y + title.length * 30 + 2); }
  }
}
function buildWidgets(list = activeWidgets()){
  widgetState.slots.clear();
  // After a scene rebuild, the old slot records can no longer tell us where its text was.
  syncWidgets(list, true);
}
function syncWidgets(list = activeWidgets(), rebuild = false){
  let changed = false, wholeChange = rebuild;
  const dirtySlots = [];
  const place = (slot,i0,i1) => {
    const w = list.find(w => w.slot === slot), old = widgetState.slots.get(slot);
    if (!w){
      if (!old || old.id !== null){ away(i0,i1); widgetState.slots.set(slot,{id:null}); changed = true; dirtySlots.push(slot); }
      return;
    }
    const notePage = w.slot.startsWith('shelf') && w.id==='local/notes' ? Math.floor(Date.now()/14000) : null;
    const listPage = w.kind === 'list' && (listPages.get(w.id) || 1) > 1 ? Math.floor(Date.now() / LIST_PAGE_MS) : null;
    // whether it has its row to itself changes where its mark goes, so it's part of the signature
    const wide = rowFree(w, list);
    const sig = JSON.stringify([w.kind,w.data,notePage,listPage,BI.ready,wide]);
    if (old && old.id === w.id && old.sig === sig) return;
    const cache = old && old.id === w.id ? old.cache : {};
    // Clear the previous occupant's tint as well as its targets.
    if (!old || old.id !== w.id) tint(i0,i1,PAL.white);
    if (typeof jsMark === 'function') jsMark('widgets');
    drawWidget({...w, wide},i0,i1,cache);
    if (typeof jsMark === 'function') jsMark(`draw ${w.id.split('/').pop()}`);
    // `carried` marks a word the swarm has to carry to its place — new, or moved across slots: the
    // frame loop holds the crisp pass off over it until it has been carried (see inkStep)
    widgetState.slots.set(slot,{id:w.id,sig,cache,widget:w,targetAt:Date.now(),i0,i1,
                                carried:!old || old.id !== w.id}); changed = true; dirtySlots.push(slot);
  };
  const slots = GlassWidgets.SLOTS;
  slots.forEach((slot,k) => place(slot, WIDGET_START + Math.floor(WIDGET_N*k/slots.length), WIDGET_START + Math.floor(WIDGET_N*(k+1)/slots.length)));
  // The shelf is one large widget across both halves, or up to two medium ones.
  const whole = list.some(w => w.slot === 'shelf'), mid = SHELF_START + Math.floor(SHELF_N / 2);
  for (const other of whole ? ['shelf-left', 'shelf-right'] : ['shelf']){
    if (widgetState.slots.has(other)){ widgetState.slots.delete(other); away(SHELF_START,SHELF_START+SHELF_N); changed = true; wholeChange = true; }
  }
  if (whole) place('shelf', SHELF_START, SHELF_START+SHELF_N);
  else { place('shelf-left', SHELF_START, mid); place('shelf-right', mid, SHELF_START+SHELF_N); }
  // The center draws with the scene’s own swarm, which center_widget leaves free for it.
  if (cur === 'center_widget') place('center', 0, Math.floor(SCENE_END * 0.25));
  else if (widgetState.slots.has('center')){ widgetState.slots.delete('center'); changed = true; wholeChange = true; }
  const noteTick = list.some(w=>w.id==='local/notes' || w.kind==='list') ? Math.floor(Date.now()/1000) : null;
  if (wholeChange || changed || widgetState.noteTick !== noteTick){
    if (typeof jsMark === 'function') jsMark('widgets');
    // only the places that changed are repainted (and, on the second's tick, the notes and lists,
    // which page by the clock); a shelf or center change of layout repaints it all
    const dirty = wholeChange ? null : new Set(dirtySlots);
    if (dirty && !changed) for (const w of list) if (w.id === 'local/notes' || w.kind === 'list') dirty.add(w.slot);
    drawWidgetText(list, dirty);
    if (typeof jsMark === 'function') jsMark('widget text');
  }
  widgetState.noteTick = noteTick;
  return changed;
}
// Now playing's cover: a plain picture in the crisp layer, over the shelf box (only the shelf
// has room for it). Its place, in the layer's coordinates; null without one.
// a picture's shape from glassd's path (/art/<id>.jpg?a=2.13); square when it doesn't say
function artAspect(src){ const m = /[?&]a=([0-9.]+)/.exec(String(src || '')); return m ? Math.max(0.5, Math.min(2.4, +m[1])) : 1; }
function npArt(w, geo){
  if (!w.data.art) return null;
  const a = artAspect(w.data.art);
  if (!geo.shelf){     // the corner form: a small picture beside its two lines, as wide as its shape
    const s = 48, wd = Math.round(s * Math.max(1, a));
    // (a note in a corner keeps to its words: they run across the row, and its picture waits for the shelf)
    return w.kind === 'message' && w.id !== 'local/notes' ? {x: geo.right ? geo.x - wd : geo.x, y: geo.y - 13, s, w: wd} : null;
  }
  if (w.kind === 'story'){ const p = storyLayout(widgetBox(geo), w.data).pic; return p && {x:p.x, y:p.y, s:p.h, w:p.w}; }
  if (w.kind === 'gallery'){ const p = galleryLayout(widgetBox(geo), w.data).pic; return p && {x:p.x, y:p.y, s:p.h, w:p.w, cls:'soft pan'}; }
  if (w.kind === 'message'){ const p = noteLayout(widgetBox(geo), w.data).pic; return p && {x:p.x, y:p.y, s:p.h, w:p.w, cls:'soft'}; }
  return npLayout(widgetBox(geo), w.data).art;
}
// A corner message's icon (when it has no cover): drawn in particles beside its two lines.
function cornerIcon(w, geo){
  if (w.kind !== 'message' || geo.shelf || npArt(w, geo) || !hasIcon(w.data.icon)) return null;
  const s = 40;
  return {x: geo.right ? geo.x - s / 2 : geo.x + s / 2, y: geo.y + 14, s};
}
// a corner widget's text, moved over to make room for its cover or icon
function besideArt(w, geo){
  if (geo.shelf) return geo;
  const a = npArt(w, geo), i = cornerIcon(w, geo);
  const room = a ? (a.w || a.s) + 12 : i ? i.s + 12 : 0;
  return room ? {...geo, x: geo.x + (geo.right ? -room : room), width: geo.width - room} : geo;
}
const widgetArt = new Map();
function syncArt(){
  const wanted = new Map();
  const music = cur === 'now_playing' ? nowPlaying() : null;
  const panel = document.getElementById('nowPlaying');
  panel.style.display = cur === 'now_playing' ? 'block' : 'none';
  if (cur === 'now_playing'){
    const title = panel.querySelector('.title'), artist = panel.querySelector('.artist');
    const titleText = music?.title || 'Nothing playing', artistText = music?.artist || '';
    if (title.textContent !== titleText) title.textContent = titleText;
    if (artist.textContent !== artistText) artist.textContent = artistText;
    const CH = 960, CW = Math.max(64, Math.round(CH * aspect));
    const slots = [...widgetState.slots].filter(([, e]) => e.id);
    const shelfHeld = slots.some(([slot]) => slot.startsWith('shelf'));
    let top = 0, bottom = CH;
    for (const [slot, {widget}] of slots){
      const geo = widgetGeometry(slot);
      const box = widget.kind === 'gauges' ? gaugeBox(widget, geo) :
        widget.kind === 'video' ? videoBox(widget, geo) :
        widget.kind === 'forecast_compact' ? forecastCornerBox(geo) : null;
      if (slot.startsWith('top-')) top = Math.max(top, box ? box.y + box.h : geo.y + 54);
      if (slot.startsWith('bottom-') || slot.startsWith('shelf')){
        bottom = Math.min(bottom, geo.shelf ? geo.y : box?.y ?? geo.y - 32);
      }
    }
    const coverLimit = !music?.art ? 0 : shelfHeld ?
      Math.min(CW * 0.5, CH * 0.27) : Math.min(CW * 0.76, CH * 0.44);
    const textHeight = artistText ? artist.offsetTop + artist.offsetHeight : title.offsetHeight;
    const layout = GlassWidgets.nowPlayingLayout({top:top + 16, bottom:bottom - 16, textHeight, coverLimit});
    panel.style.top = layout.textY + 'px';
    panel.style.maxHeight = layout.textHeight + 'px';
    if (layout.cover > 0) wanted.set('now_playing', {x:(CW-layout.cover)/2, y:layout.artY, s:layout.cover, src:music.art});
  }
  for (const [slot, e] of widgetState.slots){
    if (!e.widget?.data?.art) continue;
    const a = npArt(e.widget, widgetGeometry(slot));
    if (a) wanted.set(slot, {...a, src:e.widget.data.art});
  }
  // a list row's picture: the tile at its left, the same picture the full-screen board gives it. The
  // words leave its column out (see listBox), so nothing lands on top of anything.
  for (const [slot, e] of widgetState.slots){
    const d = e.widget?.data;
    if (!d || e.widget.kind !== 'list' || d.dense || !(d.items || []).some(it => it.art)) continue;
    const b = gaugeBox(e.widget, widgetGeometry(slot)), rows = listRows(b, d);
    d.items.slice(0, rows.fit).forEach((it, k) => {
      if (it.art) wanted.set(`${slot}#${k}`, {x:b.x, y:rows.y(k) - LIST_TILE + 12, s:LIST_TILE, src:it.art});
    });
  }
  for (const [slot, art] of widgetArt){
    if (wanted.has(slot)) continue;
    art.key = '';
    art.el.classList.remove('show');
  }
  for (const [slot, want] of wanted){
    let art = widgetArt.get(slot);
    if (!art){
      const el = document.createElement('img');
      el.className = 'widget-art';
      el.alt = '';
      panel.before(el);
      art = {el, key:''};
      widgetArt.set(slot, art);
    }
    const key = `${want.src} ${want.x} ${want.y} ${want.s} ${want.w} ${want.cls || ''}`;
    if (key === art.key) continue;
    art.key = key;
    const {el} = art;
    // a new picture where one is showing (a gallery's next): the old one fades out over it
    if (el.getAttribute('src') && el.getAttribute('src') !== want.src && el.classList.contains('show')){
      const leaving = el.cloneNode();
      el.before(leaving);
      requestAnimationFrame(() => leaving.classList.remove('show'));
      setTimeout(() => leaving.remove(), 1600);
    }
    el.className = 'widget-art' + (want.cls ? ' ' + want.cls : '') + (el.classList.contains('show') ? ' show' : '');
    Object.assign(el.style, {left:want.x+'px', top:want.y+'px', width:(want.w||want.s)+'px', height:want.s+'px'});
    if (el.getAttribute('src') !== want.src){
      el.classList.remove('show');
      el.onload = () => { if (art.key) el.classList.add('show'); };
      el.onerror = () => el.classList.remove('show');
      el.src = want.src;
    } else if (el.complete && el.naturalWidth) el.classList.add('show');
  }
}
// Now playing: the music's loudness as a scrolling waveform, oldest on the left, from what the
// mic hears in the room (the speakers don't share their audio). A quiet room is a small signal,
// so it's scaled to its own recent loudest, above its own recent floor. Only the band's own rows
// are uploaded, every frame it's showing.
const NP_COLS = 96, npHist = new Float32Array(NP_COLS), np = {ref: 0.05, floor: 0, at: 0};
function npListen(t){
  if (t - np.at < 1 / 24) return;                     // ~4 seconds across the band
  const dt = np.at ? Math.min(0.5, t - np.at) : 0;
  np.at = t;
  let e = 0;
  for (let k = 0; k < 48; k++) e += specSmooth.mic[k];
  e /= 48;
  np.floor = e < np.floor ? e : np.floor + (e - np.floor) * dt * 0.05;
  np.ref = Math.max(e, np.floor + 0.02, np.ref * Math.exp(-dt / 6));
  npHist.copyWithin(0, 1);
  npHist[NP_COLS - 1] = Math.min(1, Math.max(0, (e - np.floor) / (np.ref - np.floor)));
}
function stepNowPlaying(t){
  let listened = false;
  for (const [slot, e] of widgetState.slots){
    if (!e.widget || e.widget.kind !== 'now_playing' || e.i1 === undefined) continue;
    const heard = !!live.mic && performance.now() - live.at < 500;
    if (heard && !listened){ npListen(t); listened = true; }
    const CH = 960, CW = Math.max(64, Math.round(CH * aspect));
    const v = npLayout(widgetBox(widgetGeometry(slot)), e.widget.data), y0 = v.y, n = e.i1 - e.i0;
    for (let k = 0; k < n; k++){
      const u = k / Math.max(1, n - 1), col = Math.min(NP_COLS - 1, Math.floor(u * NP_COLS));
      // no sound feed: a slow idle ripple
      const amp = heard ? 0.04 + 0.96 * npHist[col] : 0.08 + 0.05 * Math.sin(t * 1.7 + u * 11);
      const side = (k % 2 ? 1 : -1) * (0.35 + 0.65 * ((k * 0.618) % 1));
      const i = (e.i0 + k) * 4;
      buf[i] = ((v.x0 + u * (v.x1 - v.x0)) / CW - 0.5) * 2 * aspect;
      buf[i+1] = -((y0 + side * amp * 30) / CH - 0.5) * 2;
    }
    const r0 = Math.floor(e.i0 / TEX), r1 = Math.ceil(e.i1 / TEX);
    gl.bindTexture(gl.TEXTURE_2D, targetTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, r0, TEX, r1 - r0, gl.RGBA, gl.FLOAT, buf.subarray(r0 * TEX * 4, r1 * TEX * 4));
  }
}
let dockState = null;
function syncConversationDock(force = false){
  const state = typeof stage !== 'undefined' && stage.dock && cur !== 'off' && cur !== 'ghost' ? stage.state : null;
  if (!force && dockState === state) return false;
  dockState = state;
  ccPlace();
  if (!state){ away(DOCK_START,WIDGET_START); return true; }
  if (state === 'listen'){
    const core = DOCK_START + Math.floor(DOCK_N*0.24), shellEnd = core + Math.floor(DOCK_N*0.42);
    ball(DOCK_START,core,0.020,0.25,10);
    shell(core,shellEnd,0.027,0.065,13);
    ball(shellEnd,WIDGET_START,0.046,0.9,13);
  } else ring(DOCK_START,WIDGET_START,0.065,0.035,state === 'think' ? 11 : 12);
  for (let i=DOCK_START;i<WIDGET_START;i++) buf[i*4+1] -= 0.78;
  tint(DOCK_START,WIDGET_START,PAL.white);
  return true;
}
function uploadTargets(){
  gl.bindTexture(gl.TEXTURE_2D, targetTex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, TEX, TEX, 0, gl.RGBA, gl.FLOAT, buf);
}
