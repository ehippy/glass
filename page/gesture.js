// Hand gestures from the camera (vision/hand_tracking.py through glassd's gesture_cursor).
// Nothing answers a hand until it is held up open, palm to the glass, for a moment. Then a ring
// follows the knuckles, snaps to the widget under it, and a pinch picks that widget up: the
// places it can go light up, the nearest one under the hand takes it, and opening the fingers
// drops it there (swapping with whatever was in it). A closed fist held a moment, or a hand gone
// for a couple of seconds, turns gestures off again. While the debug widget is on screen a small view draws the hand as the
// camera sees it, and the debug widget's first row says what the gestures are doing.
const gestureControl = document.getElementById('gestureControl');
const gestureCursor = document.getElementById('gestureCursor');   // a canvas: the pixel hand
const gestureFocus = document.getElementById('gestureFocus');
const gestureGhost = document.getElementById('gestureGhost');
const gestureZones = document.getElementById('gestureZones');

const OPEN_HOLD_MS = 400, FIST_HOLD_MS = 500, LOST_MS = 2000, GLIDE_MS = 55, SLOP = 28, PULL = 0.3, DEBUG_ID = 'sender/glass/debug';
// where a dragged widget can land; the shelf's middle takes it across the whole shelf
const DROP_PLACES = ['top-left', 'top-right', 'bottom-left', 'bottom-right', 'shelf-left', 'shelf', 'shelf-right'];
const BONES = [[0,1],[1,2],[2,3],[3,4],[0,5],[5,6],[6,7],[7,8],[5,9],[9,10],[10,11],[11,12],
  [9,13],[13,14],[14,15],[15,16],[13,17],[17,18],[18,19],[19,20],[0,17]];

const gesture = {
  engaged: false, openSince: null, lostTimer: 0, hand: null, seenAt: -Infinity,
  aim: null, shown: null, frame: 0, wasPinched: false,
  hover: null,     // {slot, id, label, rect} under the ring
  drag: null,      // {id, from, label} while pinched
  target: null,    // the drop place under the hand while dragging
  stamps: [], note: '',
};

// where the dragged widget can go: the center too, for a kind that can hold it
const dropPlaces = () => gesture.drag?.center ? [...DROP_PLACES, 'center'] : DROP_PLACES;

// a place's rectangle on screen (CSS px); corners take their quarter of the top or bottom band
function gestureRect(slot){
  const CH = 960, CW = Math.max(64, Math.round(CH * aspect)), b = layerBase;
  let r;
  if (slot.startsWith('shelf') || slot === 'center'){
    const g = widgetGeometry(slot);
    r = {x: g.x, y: g.y, w: g.width, h: g.height};
  } else {
    const right = slot.endsWith('right'), bottom = slot.startsWith('bottom'), band = CH * 0.16;
    r = {x: right ? CW / 2 + 4 : WX / 2, y: bottom ? CH - band - 8 : 8, w: CW / 2 - WX / 2 - 4, h: band};
  }
  return {left: b.left + r.x * b.s, top: b.top + r.y * b.s, width: r.w * b.s, height: r.h * b.s};
}
const inRect = (p, r, slop = 0) => p.x >= r.left - slop && p.x <= r.left + r.width + slop
  && p.y >= r.top - slop && p.y <= r.top + r.height + slop;
const rectCenter = r => ({x: r.left + r.width / 2, y: r.top + r.height / 2});

function widgetName(w){
  const d = w.data || {};
  const label = d.label || w.label || w.id.split('/').pop();
  return String(label).replace(/[-_]/g, ' ');
}

// the widgets on the ordinary screen (not the drawer, a full-screen view or a scene preset)
function gestureWidgets(){
  if (cur === 'widgets' || stage.overlay || stage.preset || !cameraPreview.hidden) return [];
  return [...widgetState.slots].filter(([, e]) => e.id && e.widget)
    .map(([slot, e]) => ({slot, id: e.id, label: widgetName(e.widget), rect: gestureRect(slot)}));
}

// where the hand would drop: the place under it; the shelf splits into left, whole and right thirds
function dropAt(p){
  const shelf = gestureRect('shelf');
  if (inRect(p, shelf, SLOP)){
    const t = (p.x - shelf.left) / shelf.width;
    return t < 0.36 ? 'shelf-left' : t > 0.64 ? 'shelf-right' : 'shelf';
  }
  return dropPlaces().find(slot => !slot.startsWith('shelf') && inRect(p, gestureRect(slot), SLOP)) || null;
}

function placeBox(el, r){
  Object.assign(el.style, {left: r.left + 'px', top: r.top + 'px', width: r.width + 'px', height: r.height + 'px'});
}

function showZones(){
  gestureZones.replaceChildren(...dropPlaces().map(slot => {
    const z = document.createElement('div');
    z.className = 'zone' + (slot === gesture.target ? ' target' : '') + (slot === gesture.drag?.from ? ' from' : '');
    placeBox(z, gestureRect(slot));
    return z;
  }));
}

// The pointer is the hand itself, drawn in the swarm's pixels: each bone a run of faint squares on
// a coarse grid, joints brighter, all of it flickering a little. It is drawn with the point between
// thumb and index tips on the cursor, so the fingers close on what is under them. Its shape
// glides toward each new set of landmarks the way the cursor glides toward each new point.
const HAND_PX = 260, HAND_SPAN = 150, CELL = 5, CAMERA_ASPECT = 16 / 9;
function handShape(points){
  // camera-normalized landmarks to CSS px around the pinch point, mirrored, palm length HAND_SPAN/2.6
  const P = points.map(([x, y]) => [-(x * CAMERA_ASPECT), y]);
  const palm = Math.hypot(P[9][0] - P[0][0], P[9][1] - P[0][1]) || 1, k = HAND_SPAN / 2.6 / palm;
  const ox = (P[4][0] + P[8][0]) / 2, oy = (P[4][1] + P[8][1]) / 2;
  return P.map(([x, y]) => [(x - ox) * k, (y - oy) * k]);
}
function drawHand(t){
  const g = gestureCursor.getContext('2d'), ratio = devicePixelRatio || 1;
  if (gestureCursor.width !== HAND_PX * ratio){ gestureCursor.width = gestureCursor.height = HAND_PX * ratio; }
  g.setTransform(ratio, 0, 0, ratio, HAND_PX * ratio / 2, HAND_PX * ratio / 2);
  g.clearRect(-HAND_PX / 2, -HAND_PX / 2, HAND_PX, HAND_PX);
  const target = gesture.hand?.points?.length === 21 ? handShape(gesture.hand.points) : null;
  if (target){
    const prev = gesture.shape, k = prev ? 1 - Math.exp(-(t - (gesture.shapeAt ?? t)) / GLIDE_MS) : 1;
    gesture.shape = prev ? prev.map(([x, y], i) => [x + (target[i][0] - x) * k, y + (target[i][1] - y) * k]) : target;
  }
  gesture.shapeAt = t;
  const S = gesture.shape;
  if (!S) return;
  const pinched = gesture.hand?.pinched, seed = Math.floor(t / 90);
  const cells = new Map();
  const mark = (x, y, a) => {
    const key = `${Math.round(x / CELL)},${Math.round(y / CELL)}`;
    cells.set(key, Math.max(cells.get(key) || 0, a));
  };
  for (const [a, b] of BONES){
    const n = Math.max(2, Math.ceil(Math.hypot(S[b][0] - S[a][0], S[b][1] - S[a][1]) / (CELL * 0.8)));
    for (let i = 0; i <= n; i++) mark(S[a][0] + (S[b][0] - S[a][0]) * i / n, S[a][1] + (S[b][1] - S[a][1]) * i / n, 0.45);
  }
  // the palm filled in faintly, between the wrist and the knuckles
  for (const [a, b, c] of [[0, 5, 9], [0, 9, 13], [0, 13, 17], [0, 1, 5]])
    for (let u = 0.15; u < 1; u += 0.2) for (let v = 0.15; u + v < 1; v += 0.2)
      mark(S[a][0] + (S[b][0] - S[a][0]) * u + (S[c][0] - S[a][0]) * v, S[a][1] + (S[b][1] - S[a][1]) * u + (S[c][1] - S[a][1]) * v, 0.16);
  for (const p of S) mark(p[0], p[1], 0.8);
  // the fingertips that pinch, brightest: the hot spot
  mark(S[4][0], S[4][1], pinched ? 1 : 0.9); mark(S[8][0], S[8][1], pinched ? 1 : 0.9);
  // the glow is a faint wider square under each one: a canvas shadowBlur per square cost the Pi's
  // GPU process most of a core and dropped frames while a hand was up
  const glow = pinched ? 0.3 : 0.18, G2 = CELL + 4;
  for (const [key, a] of cells){
    const [cx, cy] = key.split(',').map(Number);
    const flicker = 0.75 + 0.25 * Math.sin((cx * 12.9898 + cy * 78.233 + seed) * 43758.5453 % 6.283);
    g.fillStyle = `rgba(210,255,255,${(a * flicker * glow).toFixed(3)})`;
    g.fillRect(cx * CELL - G2 / 2, cy * CELL - G2 / 2, G2, G2);
    g.fillStyle = `rgba(210,255,255,${(a * flicker).toFixed(3)})`;
    g.fillRect(cx * CELL - CELL / 2 + 0.5, cy * CELL - CELL / 2 + 0.5, CELL - 1, CELL - 1);
  }
}

function glideGesture(t){
  gesture.frame = 0;
  if (!gesture.aim) return;
  // snapping: the ring leans toward the middle of the widget, or the drop place, it is over
  const snap = gesture.drag ? (gesture.target && rectCenter(gestureRect(gesture.target)))
    : gesture.hover && rectCenter(gesture.hover.rect);
  const goal = snap ? {x: gesture.aim.x + (snap.x - gesture.aim.x) * PULL, y: gesture.aim.y + (snap.y - gesture.aim.y) * PULL} : gesture.aim;
  const prev = gesture.shown, k = prev ? 1 - Math.exp(-(t - prev.t) / GLIDE_MS) : 1;
  gesture.shown = prev ? {x: prev.x + (goal.x - prev.x) * k, y: prev.y + (goal.y - prev.y) * k, t} : {...goal, t};
  gestureCursor.style.transform = `translate(${gesture.shown.x}px,${gesture.shown.y}px) translate(-50%,-50%)`;
  drawHand(t);
  if (gesture.drag) gestureGhost.style.transform = `translate(${gesture.shown.x}px,${gesture.shown.y}px) translate(-50%,-220%)`;
  // the hand keeps its flicker going while it is up
  if (gesture.engaged) gesture.frame = requestAnimationFrame(glideGesture);
}

function setWidgetPlace(id, slot){
  return fetch('/api/settings/widget', {method: 'PUT', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({id, action: 'show', slot})}).then(r => { if (!r.ok) throw new Error(`HTTP ${r.status}`); });
}

// drop the dragged widget; whatever single widget held that place takes the one it left
async function dropWidget(drag, slot){
  const r = gestureRect(slot), CW = Math.max(64, Math.round(960 * aspect));
  const [sx, sy] = toSim((rectCenter(r).x - layerBase.left) / layerBase.s, (rectCenter(r).y - layerBase.top) / layerBase.s, CW, 960);
  kick(sx, sy, 0.12, 0.35);
  const there = slot === 'shelf'
    ? null
    : [...widgetState.slots].find(([s, e]) => s === slot && e.id && e.id !== drag.id)?.[1];
  gesture.note = `moved ${drag.label} → ${slot}`;
  try {
    if (there && drag.from !== 'center') await setWidgetPlace(there.id, drag.from);
    await setWidgetPlace(drag.id, slot);
  } catch (e){
    gesture.note = `move failed: ${e.message}`;
  }
}

function endDrag(drop){
  const {drag, target} = gesture;
  gesture.drag = gesture.target = null;
  gestureGhost.hidden = true;
  gestureZones.replaceChildren();
  gestureControl.classList.remove('dragging');
  if (drop && drag && target && target !== drag.from) dropWidget(drag, target);
  else if (drag) gesture.note = `put ${drag.label} back`;
}

function disengage(){
  if (gesture.drag) endDrag(false);
  gesture.engaged = false;
  gesture.openSince = null;
  gesture.hover = null;
  gestureControl.hidden = true;
  gestureFocus.hidden = true;
}

function clearGesture(){
  clearTimeout(gesture.lostTimer);
  cancelAnimationFrame(gesture.frame);
  gesture.frame = 0;
  gesture.aim = gesture.shown = gesture.hand = gesture.shape = null;
  gesture.wasPinched = false;
  disengage();
}

function updateGesture(hand){
  if (!hand || document.hidden || !live.on || live.state === 'off'){
    if (!hand && gesture.engaged && live.on && live.state !== 'off'){
      // lost the hand: hold the ring a moment in case it comes straight back
      // a widget being dragged stays held: the hand often comes back within a second
      gesture.hand = null;
      gestureCursor.classList.add('lost');
      clearTimeout(gesture.lostTimer);
      gesture.lostTimer = setTimeout(clearGesture, LOST_MS);
      return;
    }
    clearGesture();
    return;
  }
  const now = performance.now();
  clearTimeout(gesture.lostTimer);
  gesture.lostTimer = setTimeout(clearGesture, LOST_MS);
  gesture.hand = hand;
  gesture.seenAt = now;
  gesture.stamps = [...gesture.stamps.filter(t => now - t < 1000), now];
  gestureCursor.classList.remove('lost');
  gesture.aim = {x: hand.x * innerWidth, y: hand.y * innerHeight};

  if (!gesture.engaged){
    gesture.openSince = hand.open ? gesture.openSince ?? now : null;
    if (gesture.openSince != null && now - gesture.openSince >= OPEN_HOLD_MS){
      gesture.engaged = true;
      gesture.wasPinched = hand.pinched;
      gesture.note = 'on (open palm)';
      gestureControl.hidden = false;
      gesture.shown = null;
    }
    if (!gesture.engaged) return;
  }

  // a closed fist held a moment turns gestures off (not mid-drag: a fist there is a hard pinch)
  gesture.fistSince = hand.fist && !gesture.drag ? gesture.fistSince ?? now : null;
  if (gesture.fistSince != null && now - gesture.fistSince >= FIST_HOLD_MS){
    gesture.fistSince = null;
    gesture.note = 'off (fist)';
    disengage();
    cancelAnimationFrame(gesture.frame);
    gesture.frame = 0;
    gesture.shape = null;
    return;
  }
  if (!gesture.frame) gesture.frame = requestAnimationFrame(glideGesture);
  gestureCursor.classList.toggle('pinched', hand.pinched);
  if (gesture.drag){
    gesture.target = dropAt(gesture.aim);
    showZones();
    if (!hand.pinched) endDrag(true);
  } else {
    const widgets = gestureWidgets();
    gesture.hover = widgets.find(w => inRect(gesture.aim, w.rect, gesture.hover?.slot === w.slot ? SLOP * 2 : SLOP)) || null;
    if (hand.pinched && !gesture.wasPinched && gesture.hover){
      const {id, slot, label} = gesture.hover;
      const kind = widgetState.slots.get(slot)?.widget?.kind;
      gesture.drag = {id, from: slot, label, center: GlassWidgets.CENTER_KINDS.includes(kind)};
      gesture.target = slot;
      gestureGhost.textContent = label;
      gestureGhost.hidden = false;
      gestureControl.classList.add('dragging');
      gesture.note = `holding ${label}`;
      showZones();
    }
  }
  const focus = gesture.drag ? null : gesture.hover?.rect;
  gestureFocus.hidden = !focus;
  if (focus) placeBox(gestureFocus, focus);
  gesture.wasPinched = hand.pinched;
}

function gestureState(){
  if (gesture.drag) return gesture.target && gesture.target !== gesture.drag.from
    ? `dragging ${gesture.drag.label} → ${gesture.target}` : `holding ${gesture.drag.label}`;
  if (gesture.engaged) return gesture.hand ? (gesture.hover ? `on · over ${gesture.hover.label}` : 'on') : 'on · hand lost';
  if (!gesture.hand) return 'off · say "gestures on"';
  return gesture.openSince != null ? 'off · open palm, hold it…' : 'off · show an open palm';
  // (an engaged hand making a fist reads 'on' until it has been held long enough)
}

// the first row of the debug widget, while a hand has been seen lately (the page adds it to the
// widget's data in widgetInputs; it changes once a second so the swarm isn't redrawn per frame)
// The debug widget's first rows (the page adds them to its data in widgetInputs): what gestures
// are doing, while a hand has been seen lately, and the frame rates: the display's, and with a
// hand the camera's, the hand updates reaching the page, and how long a look takes and where.
// They change once a second, so the swarm isn't redrawn per frame.
let debugRates = {at: -Infinity};
function gestureDebugRows(){
  const now = performance.now(), recent = now - gesture.seenAt <= 15000, h = gesture.hand;
  if (now - debugRates.at >= 1000) debugRates = {at: now, hands: gesture.stamps.filter(t => now - t < 1000).length,
    display: Math.round(typeof fps === 'number' ? fps : 0), camera: h?.fps, ms: h?.ms, source: h?.source};
  const r = debugRates;
  const frames = [`display ${r.display} fps`];
  if (recent){
    if (r.camera != null) frames.push(`camera ${Math.round(r.camera)} fps`);
    frames.push(`hands ${r.hands}/s` + (r.ms != null ? ` · ${r.ms.toFixed(1)} ms` + (r.source ? ` on the ${r.source}` : '') : ''));
  }
  const rows = [{text: `frames: ${frames.join(' · ')}`}];
  if (recent){
    const bits = [gestureState(), h && (h.pinched ? 'pinched' : h.open ? 'open palm' : h.fist ? 'fist' : null), gesture.note].filter(Boolean);
    // no state, so no mark: a mark beside a row whose words change by the second re-plans the widget's particles
    rows.unshift({text: `gesture: ${bits.join(' · ')}`});
  }
  return rows;
}

addEventListener('visibilitychange', clearGesture);
