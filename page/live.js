'use strict';
// The live feed from glassd: audio, messages, web pages, pops, captions.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- live feed from glassd ----------
// When served by glassd, /ws streams assistant state and audio features. The
// first state message switches the page from the demo loop to live mode; if
// the socket drops for a while, the demo loop resumes.
//   {t:'state', state:'off'|'ambient'|'listen'|'think'|'speak'}
//   {t:'audio', mic:{lvl,b:[bass,mid,treb]}, voice:{...}}   ~60 Hz, all 0..1
//   {t:'show', scene:'clock'|'weather'|..., hold:seconds}     from a tool or the command API
//   {t:'glitch', kind:'quiver'|'pop'|'flick'}
//   binary: raw waveform + spectrum frames, see onAudioFrame
//   {t:'heard'|'say', text}   {t:'hearing', text}: live caption while you're still talking
const stage = new GlassStage.Stage();
let centerSaved = {};
try { centerSaved = JSON.parse(localStorage.getItem('mirror.center') || '{}'); } catch (_) {}
const center = new GlassStage.Center(centerSaved);
// the music to feature: the Sonos main card (its cover, the mirror's room first) over other rooms' small cards
function nowPlaying(){
  const all = externalWidgets.filter(w => w.kind === 'now_playing' && w.expires_ms > Date.now()
    && !widgetPreferences[`sender/${w.source}/${w.id}`]?.hidden);
  return all.find(w => w.id === 'now') || all[0];
}
function centerScene(){
  return center.scene(Date.now(), scene => scene === 'now_playing' ? !!nowPlaying()
    : scene === 'weather' ? !!weatherNow : scene === 'notes' ? !!notesLive.length : true);
}
var live = {on: false, at: 0, mic: null, voice: null, caption: '', state: null,
            s: {lvl: 0, bass: 0, mid: 0, treb: 0}};
const STATE_SCENE = {off: 'off', ambient: 'ambient', idle: 'ambient', listen: 'listen', think: 'think', speak: 'speak'};
function refreshStage(){
  if (stage.content === 'timer' && !nextTimer() && !timerDone && !stage.overlay) stage.dismiss();
  let next = stage.scene(performance.now(),sceneFor(live.state || 'ambient'));
  // a saved scene with a widget in the center rests on that, like one pinned there, not on the clock
  if (next === 'ambient' && stage.preset && !stage.overlay && centerPinned(stage.preset)){ next = 'center_widget'; stage.centerTaken = true; }
  const dim = stage.preset && !stage.overlay ? 1 - Math.min(1, Math.max(0.08, Number(stage.preset.brightness) || 1)) : 0;
  const shade = document.getElementById('sceneDim');
  if (shade.style.opacity !== String(dim)) shade.style.opacity = String(dim);
  // Let her fold back into the orb on dismissal. A new request or
  // screen-off always takes the stage immediately.
  if (cur === 'ghost' && ghostExit !== null && sceneT < ghostExit &&
      next !== 'off' && !stage.content && !stage.overlay && !stage.preset) return;
  if (live.on && next !== cur) setScene(next);
}
// what a state looks like right now: resting with a timer running shows the countdown, not the clock
// a widget he put in the center holds it through a conversation (her ring docks small at the
// bottom); otherwise the clock or the music rests there, and her ring takes the middle to talk
function centerPinned(preset){
  return GlassWidgets.candidates(widgetInputs('ambient', preset), Date.now()).some(w => w.size === 'large');
}
const sceneFor = state => {
  const sc = STATE_SCENE[state] || 'ambient', held = sc !== 'off' && centerPinned();
  stage.centerTaken = held;
  if (sc === 'ambient') return nextTimer() ? 'timer' : held ? 'center_widget' : centerScene();
  return held ? 'center_widget' : sc;
};
// Auto-gain, per source and per band: a noise floor that drops fast and creeps up
// slowly, and a peak that jumps up and decays over a few seconds. Reporting where
// the signal sits between them means a noisy room reads as ~0, not as constant sound.
const agc = floor => ({floor, peak: floor + 0.3});
const AGC = {mic: [agc(0.3), agc(0.2), agc(0.2), agc(0.1)], voice: [agc(0), agc(0), agc(0), agc(0)]};
function gain(g, x, dt){
  g.floor += (x - g.floor) * Math.min(1, dt * (x < g.floor ? 3 : 0.08));
  g.peak = Math.max(x, g.peak - dt * 0.12);
  const n = Math.max(0, Math.min(1, (x - g.floor - 0.03) / Math.max(0.2, g.peak - g.floor)));
  return Math.pow(n, 1.6);   // expand: continuous speech otherwise sits near the top and stops reading as syllables

}
const feat = f => f ? [f.lvl, f.b[0], f.b[1], f.b[2]] : [0, 0, 0, 0];
// Smoothed, gain-normalized features from whichever source matters right now
// ({lvl, bass, mid, treb, onset}, all 0..1); null when there's no feed.
function liveAudio(dt){
  if (!live.on || performance.now() - live.at > 500) return null;
  // both gains keep tracking so neither starts cold when the source switches
  const mic = feat(live.mic).map((x, i) => gain(AGC.mic[i], x, dt));
  const voice = feat(live.voice).map((x, i) => gain(AGC.voice[i], x, dt));
  // while speaking, follow glassd's own playback; if something else is talking (gabbie mode) the mic hears it
  const useVoice = live.state === 'speak' && live.voice && live.voice.lvl > 0.05;
  const src = useVoice ? voice : mic;
  live.s.src = useVoice ? 'voice' : 'mic';
  const s = live.s, k = Math.min(1, dt * 30);
  // very fast attack, slower release, so syllables punch and then breathe out
  const ease = (o, n) => o + (n - o) * (n > o ? k : k * 0.32);
  s.lvl = ease(s.lvl, src[0]); s.bass = ease(s.bass, src[1]); s.mid = ease(s.mid, src[2]); s.treb = ease(s.treb, src[3]);
  // onset: how far the level just jumped above its own recent average (plosives, claps, a door)
  s.slow = (s.slow || 0) + (s.lvl - (s.slow || 0)) * Math.min(1, dt * 3);
  s.onset = Math.max(0, s.lvl - s.slow);
  return s;
}
// Binary frames from glassd: [1, mic wave 256, mic spectrum 64, voice wave 256, voice spectrum 64].
// Waves go to the texture as-is; spectra are smoothed per bin and stretched to its width.
const specSmooth = {mic: new Float32Array(64), voice: new Float32Array(64)};
let audioDirty = false;
function onAudioFrame(b){
  if (b[0] !== 1 || b.length < 641) return;
  audioBytes.set(b.subarray(1, 257), 0);
  audioBytes.set(b.subarray(321, 577), AUDIO_W * 2);
  [['mic', 257, 1], ['voice', 577, 3]].forEach(([src, at, row]) => {
    const sm = specSmooth[src];
    let lo = 1, hi = 0;
    for (let k = 0; k < 64; k++){
      const x = b[at + k] / 255;
      sm[k] += (x - sm[k]) * (x > sm[k] ? 0.6 : 0.18);   // quick to rise, slower to fall
      lo = Math.min(lo, sm[k]); hi = Math.max(hi, sm[k]);
    }
    // shape only (loudness comes in through uScope), so a quiet room doesn't look like a loud one
    const span = Math.max(0.15, hi - lo);
    for (let x = 0; x < AUDIO_W; x++){
      const f = x / (AUDIO_W - 1) * 63, k = Math.floor(f), t = f - k;
      const v = sm[k] + ((sm[Math.min(63, k + 1)] - sm[k]) * t);
      audioBytes[AUDIO_W * row + x] = Math.max(0, Math.min(255, (v - lo) / span * 255));
    }
  });
  audioDirty = true;
}
// One message from glassd. Also exposed as __mirror.feed so a disconnected tab (?live=0) can be driven by hand.
const cameraPreview = document.getElementById('cameraPreview');
let cameraPreviewTimer;
function clearCameraPreview(){
  clearTimeout(cameraPreviewTimer);
  cameraPreview.hidden = true;
  cameraPreview.removeAttribute('src');
}
function handleLive(m){
  if (m.t === 'gesture_cursor' && KIOSK){ updateGesture(m.hand); return; }
  if (m.t === 'perf'){ startPerf(m); return; }
  if (m.t === 'holiday'){ holidaySet(m.look, m.name); return; }
  if (m.t === 'scene_preset_end'){ stage.preset = null; refreshStage(); return; }
  if (m.t === 'camera_preview' && KIOSK){
    cameraPreview.src = 'data:image/jpeg;base64,' + m.jpeg;
    cameraPreview.hidden = false;
    clearTimeout(cameraPreviewTimer);
    cameraPreviewTimer = setTimeout(clearCameraPreview, 20000);
    return;
  }
  if (m.t === 'widget_rotations'){
    widgetRotations = Array.isArray(m.slots) ? m.slots : [];
    return;
  }
  if (m.t === 'center'){
    center.configure(m);
    try { localStorage.setItem('mirror.center', JSON.stringify(center)); } catch (_) {}
    refreshStage(); return;
  }
  if (m.t === 'boot'){
    if (serverBoot !== null && serverBoot !== m.id){ showStartup(); scatterAll(); }
    serverBoot = m.id;
    // a restarted glassd doesn't know what video is playing full screen: tell it
    if (window.glassVideo) glassVideo.report(x => displaySocket && displaySocket.readyState === 1 && displaySocket.send(JSON.stringify(x)));
    return;
  }
  if (m.t === 'video_page'){
    if (window.glassVideo) glassVideo.handle(m, x => displaySocket && displaySocket.readyState === 1 && displaySocket.send(JSON.stringify(x)));
    if (m.src && cur === 'video') uploadScene(true);   // a new shape for the frame
    if (syncWidgets()) uploadTargets();                // its widget comes and goes with it
    return;
  }
  if (m.t === 'screen_probe'){ pendingScreenProbe=m.probe; screenReportAt=-Infinity; reportScreen(performance.now()); return; }
  if (m.t === 'startup'){ showStartup(); scatterAll(); return; }
  if (m.t === 'audio'){ live.mic = m.mic; live.voice = m.voice; live.at = performance.now(); return; }
  if (m.t === 'state' && STATE_SCENE[m.state]){
    if (!live.on){ live.on = true; auto = false; }
    live.state = m.state;
    // captions linger a few seconds after she goes back to rest, and vanish with the screen
    if (m.state === 'off'){ clearGesture(); clearCameraPreview(); cc.el.classList.remove('show'); webShow({url:null}); }
    else if (m.state === 'ambient' && cc.el.classList.contains('show')) ccShow(3500);
    stage.setState(m.state);
    refreshStage();
  } else if (m.t === 'weather'){
    weatherNow=m.weather; weatherWidgetUntil=Date.now()+WEATHER_LINGER_MS;
    if(syncWidgets()) uploadTargets();
  } else if (m.t === 'timers'){
    const before = timersLive;
    timersLive = m.timers || [];
    if (timersLive.some(t => !before.some(b => b.label === t.label && b.ends_ms === t.ends_ms)) && timersLive.length >= before.length)
      hint(`Ask ${say('how much time is left?')}`);
    if (stage.content === 'timer' && !nextTimer() && !timerDone) stage.dismiss();
    refreshStage();
  } else if (m.t === 'show' && m.scene && (PHYS[m.scene] || m.scene === 'widgets')){
    // Older daemons may still open the retired drawer scene.
    if (m.scene === 'widgets') m = {...m, scene:'widget_catalog',
      catalog_action:m.drawer_action === 'next' ? 'catalog_next' : m.drawer_action === 'previous' ? 'catalog_previous' : 'catalog'};
    if (m.scene === 'wiki') wikiArticle = m.article || null;
    if (m.scene === 'picture') pictureShown = m.picture || null;
    if (m.scene === 'weather_week') forecastWeek = Array.isArray(m.week) ? m.week.slice(0,7) : [];
    if (m.weather){ weatherNow = m.weather; weatherWidgetUntil = Date.now() + WEATHER_LINGER_MS; }
    if (m.scene === 'timer'){
      clearTimeout(live.doneT);
      timerDone = m.done || null;
      if (timerDone) live.doneT = setTimeout(() => { timerDone = null; }, (m.hold || 8) * 1000);
    }
    if (m.scene === 'widget'){
      // the rotation view: glassd opens it with target 'all'; the sweep runs on the page
      bigRotOn = m.target === 'all';
      bigRot = {id: null, i: -1, at: 0};
      bigTarget = m.target || null;
      if (bigRotOn) bigTarget = (bigRot = bigRotateNext(bigRotateIds(Date.now()), bigRot, Date.now())).id || 'all';
      bigLast = null;
    }
    live.on = true; auto = false;
    const previous = cur;
    stage.show(m,performance.now());
    refreshStage();
    if (previous === cur && cur === m.scene) setScene(m.scene);
    if (m.scene === 'widget_catalog') moveCatalog(m.catalog_action);
    if (m.scene === 'timer' && m.done) fxBell();
  } else if (m.t === 'dismiss_screen'){
    if (cur === 'ghost' && ghostExit === null) ghostExit = sceneT+1.4;
    clearCameraPreview();
    stage.dismiss(); refreshStage(); webShow({url:null});
  } else if (m.t === 'glitch'){ glitch(m.kind || undefined); }
  else if (m.t === 'heard'){ live.caption = '> ' + m.text; ccHeard(m.text); fxWords(m.text); }
  else if (m.t === 'hearing'){ ccHearing(m.text); }
  else if (m.t === 'say'){
    ghostSpeech(m.text,m.ms,performance.now());
    live.caption = m.text; ccSay(m.text, m.ms);
    if (/\b(hee|hehe|haha|ha|hah)\b/i.test(m.text)) wobble = 1;     // a laugh bounces the ring
  }
  else if (m.t === 'say_cut'){ ghostLine = null; ccCut(); collapse = 1; }   // talked over: her ring falls in on itself
  else if (m.t === 'abilities'){ abilities = {wake: m.wake || 'mirror', tips: !!m.tips, examples: m.examples || []}; }
  else if (m.t === 'relay'){
    if (m.phase === 'delivered' || m.phase === 'sent') hint(`Ask ${say(`what did ${titleCase(m.agent)} say?`)}`);
    if (m.phase === 'sending') fxSend(m.agent);
    else if (m.phase === 'reply') fxReply(m.agent);
    else if (fx[1].e && fx[1].agent === m.agent) fx[1].outcome = m.phase;
  }
  else if (m.t === 'not_for_me'){ fxShrug(); }
  else if (m.t === 'thinking'){ thinkOpen = 1; }
  else if (m.t === 'sky'){ skyNow = m; if (cur === 'ambient') uploadScene(true); else if (syncWidgets()) uploadTargets(); }
  else if (m.t === 'agenda'){ agendaLive = m.events || []; if (cur === 'widget') renderBig(); if (syncWidgets()) uploadTargets(); }
  else if (m.t === 'pop'){ showPop(m); }
  else if (m.t === 'cast'){ castCode(m.pairing); }
  else if (m.t === 'web'){ webShow(m); }
  else if (m.t === 'network'){ networkLive = m.issues || []; if (syncWidgets()) uploadTargets(); }
  else if (m.t === 'widgets'){
    externalWidgets = (m.widgets || []).filter(w => w.source !== 'axon' || w.id !== 'activity');
    if (cur === 'widget_catalog') renderCatalog();
    // the widget on the full screen updates in place, and the view closes if it went away;
    // in the rotation an expired widget only yields to the next one (the frame tick lands it)
    if (cur === 'widget'){
      if (bigWidget()) uploadScene(true);
      else if (bigRotOn) bigTarget = 'all';
      else { stage.dismiss(); refreshStage(); }
    }
  }
  else if (m.t === 'widget_catalog'){ widgetCatalog = m.entries || []; if (cur === 'widget_catalog') renderCatalog(); }
  else if (m.t === 'widget_preferences'){ widgetPreferences = m.preferences || {}; refreshStage(); }
  else if (m.t === 'notes'){
    // what the note widget showed just before, for sweeping a dismissed note away as dust
    const showing = [...widgetState.slots.values()].some(sl => sl.id === 'local/notes');
    const before = notesLive, lines = showing ? (widgetState.renderedText.get('local/notes') || []).slice() : [];
    notesLive = m.notes || [];
    // the last one cleared: the view has nothing left to show
    if (cur === 'notes'){ if (notesLive.length) uploadScene(true); else { stage.dismiss(); refreshStage(); } }
    const gone = before.filter(n => !notesLive.some(x => x.id === n.id));
    const fresh = notesLive.filter(n => !before.some(x => x.id === n.id));
    if (syncWidgets()) uploadTargets();
    if (fresh.length && live.notesSeen){
      fxNoteArrives(fresh[0], widgetState.renderedText.get('local/notes'));
      if (fresh[0].level !== 'info') hint(`Say ${say('got it')} to clear it`);
    }
    else if (gone.length && lines.length) fxSweep(lines);
    live.notesSeen = true;    // the first list is the backlog on connect, not news
  }
  else if (m.t === 'captions'){ cc.on = !!m.on; if (!cc.on) cc.el.classList.remove('show'); }
}
// ---------- web pages ----------
// {"t":"web","url","title","zoom","n"} from glassd (web.rs) frames a page over the glass, inset so the
// swarm still shows around it; {"t":"web","url":null}, "clear the screen" and the mirror going off take
// it down. zoom < 1 lays the page out wider than the frame and scales it to fit; a new n reloads it.
const web = {el: document.getElementById('web'), url: null, title: '', zoom: 1, n: 0, loaded: false, hideT: 0};
function webPlace(){
  if (!web.url) return;
  const r = canvas.getBoundingClientRect();
  const box = {left: r.left + r.width * 0.04, top: r.top + r.height * 0.13, width: r.width * 0.92, height: r.height * 0.72};
  Object.assign(web.el.style, {left: box.left + 'px', top: box.top + 'px', width: box.width + 'px', height: box.height + 'px'});
  const f = web.el.querySelector('iframe');
  if (f) Object.assign(f.style, {width: box.width / web.zoom + 'px', height: box.height / web.zoom + 'px', transform: `scale(${web.zoom})`});
}
function webShow(m){
  clearTimeout(web.hideT);
  if (!m.url){
    if (!web.url) return;
    web.url = null; web.loaded = false;
    web.el.classList.remove('show');
    web.hideT = setTimeout(() => { web.el.style.display = 'none'; web.el.replaceChildren(); }, 700);
    return;
  }
  const zoom = Number(m.zoom) > 0.2 && Number(m.zoom) <= 3 ? Number(m.zoom) : 1;
  const same = web.url === m.url && web.n === m.n;
  Object.assign(web, {url: m.url, title: m.title || '', zoom, n: m.n || 0});
  if (!same){
    const f = document.createElement('iframe');
    f.setAttribute('referrerpolicy', 'no-referrer');
    f.setAttribute('scrolling', 'no');   // dashboards fit; a scrollbar on the glass is just clutter
    f.setAttribute('sandbox', 'allow-scripts allow-same-origin');
    f.tabIndex = -1;
    web.loaded = false;
    f.addEventListener('load', () => { web.loaded = true; });
    f.src = m.url;
    web.el.replaceChildren(f);
  }
  web.el.style.display = 'block';
  webPlace();
  requestAnimationFrame(() => web.el.classList.add('show'));
}
addEventListener('resize', () => setTimeout(webPlace, 200));   // after the canvas resizes

// ---------- the casting code ----------
// {"t":"cast","pairing":"4821"|null} from glassd (cast.rs). Without this code a phone can't get in, so it
// takes the whole glass rather than being a note, which a layout may hide. glassd says when it's over.
function castCode(code){
  const el = document.getElementById('castCode');
  if (code) el.querySelector('.digits').textContent = code;
  el.hidden = !code;
}

// ---------- status pops ----------
// A change glassd wants seen for a moment: {"t":"pop", text, level?: 0-1 (a bar), value?, kind?:
// ok|warn|off (a dot), ms?}. It drops in under the hint line with a small push to the swarm, holds,
// then lifts away; a new one replaces it in place, so a run of "louder"s just moves the bar.
const pop = {el: document.getElementById('pop'), hideT: 0, offT: 0};
function showPop(m){
  const el = pop.el, level = typeof m.level === 'number' ? Math.max(0, Math.min(1, m.level)) : null;
  const was = el.classList.contains('show') && !el.classList.contains('out');
  el.querySelector('.label').textContent = m.text || '';
  el.querySelector('.v').textContent = m.value == null ? '' : String(m.value);
  el.className = ['show', level == null ? '' : 'level', ['ok', 'warn', 'off'].includes(m.kind) ? m.kind : ''].filter(Boolean).join(' ');
  if (level != null) el.querySelector('.bar i').style.width = (level * 100).toFixed(1) + '%';
  if (!was){
    const CW = Math.max(64, Math.round(960 * aspect));
    const [x, y] = toSim(CW / 2, 100, CW, 960);
    kick(x, y, 0.09, 0.3);
  }
  clearTimeout(pop.hideT); clearTimeout(pop.offT);
  pop.hideT = setTimeout(() => {
    el.classList.add('out'); el.classList.remove('show');
    pop.offT = setTimeout(() => el.classList.remove('out'), 600);
  }, Math.max(600, Math.min(6000, m.ms || 1700)));
}

// ---------- captions ----------
// Both sides of the conversation: what you said (whole utterance, once it's transcribed)
// and what she's saying, her words revealed in time with her voice from each clip's length.
const cc = {el: document.getElementById('cc'), you: document.getElementById('ccYou'), her: document.getElementById('ccHer'),
            on: Q.get('cc') === '1', timers: [], hideT: 0};
function ccPlace(){
  const r = canvas.getBoundingClientRect();
  cc.el.style.left = r.left + 'px'; cc.el.style.width = r.width + 'px';
  cc.el.style.bottom = (innerHeight - r.bottom + r.height * (stage.dock ? 0.16 : 0.05)) + 'px';
  cc.el.style.fontSize = TYPE.title.size * r.height / 960 + 'px';
  layerPlace();
}
function ccShow(holdMs){
  if (!cc.on) return;
  cc.el.classList.add('show');
  clearTimeout(cc.hideT);
  cc.hideT = setTimeout(() => cc.el.classList.remove('show'), holdMs);
}
function ccStopReveal(){ cc.timers.forEach(clearTimeout); cc.timers = []; }
function ccHeard(text){
  ccStopReveal();
  cc.you.textContent = text; cc.her.textContent = '';
  cc.you.classList.remove('partial');
  ccShow(9000);
}
// what you've said so far, while you're still talking; the final transcript replaces it
function ccHearing(text){
  ccHeard(text + '\u2026');
  cc.you.classList.add('partial');
}
function ccSay(text, ms){
  ccStopReveal();
  cc.her.textContent = '';
  const words = text.split(/\s+/).filter(Boolean);
  // spread the words over the clip, longer words getting more time; hidden words keep their
  // space so the line doesn't reflow as it fills in
  const dur = (ms || words.length * 330) * 0.92;
  const weights = words.map(w => w.length + 2), sum = weights.reduce((a, b) => a + b, 0) || 1;
  let t = 0;
  words.forEach((w, i) => {
    const s = document.createElement('span'); s.className = 'w'; s.textContent = w + ' ';
    cc.her.appendChild(s);
    cc.timers.push(setTimeout(() => s.classList.add('on'), t));
    t += dur * weights[i] / sum;
  });
  ccShow((ms || 3000) + 6000);
}
function ccCut(){
  ccStopReveal();
  cc.her.querySelectorAll('.w:not(.on)').forEach(s => s.remove());
  cc.her.append('\u2014');
  ccShow(5000);
}
addEventListener('visibilitychange',()=>{clearGesture();screenReportAt=-Infinity;reportScreen(performance.now());});
function connectLive(){
  if (!location.protocol.startsWith('http') || Q.get('live') === '0') return;
  let ws;
  const query = new URLSearchParams({startup:String(!pageHelloSent), kiosk:String(KIOSK)});
  try { ws = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/ws?' + query); }
  catch (e) { return; }
  ws.onopen = () => { pageHelloSent = true; displaySocket=ws; screenReportAt=-Infinity; };
  ws.binaryType = 'arraybuffer';
  ws.onmessage = ev => {
    if (ev.data instanceof ArrayBuffer){ onAudioFrame(new Uint8Array(ev.data)); return; }
    let m; try { m = JSON.parse(ev.data); } catch (e) { return; }
    const t = performance.now();
    handleLive(m);
    if (typeof perfMessage === 'function') perfMessage(m.t, performance.now() - t);
  };
  ws.onclose = () => {
    if(displaySocket===ws){ displaySocket=null; clearGesture(); clearCameraPreview(); }
    // glassd went away (restart, crash): rest on the dim clock until it's back, the same as her
    // own ambient state, rather than the demo loop. A page that never connected (a plain http
    // server, ?live=0) still runs the demo.
    clearTimeout(connectLive.t);
    connectLive.t = setTimeout(() => {
      if (live.on && live.state !== 'ambient' && live.state !== 'off') handleLive({t: 'state', state: 'ambient'});
      connectLive();
    }, 3000);
  };
}
connectLive();
