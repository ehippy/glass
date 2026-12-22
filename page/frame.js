'use strict';
// The frame loop, the test hook (window.__mirror) and the screen report.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- frame loop ----------
const EMPTY = gl.createVertexArray();
gl.bindVertexArray(EMPTY);

let last = performance.now(), angle = 0, rotNow = 0, pulseAmt = 0, tAll = 0;
let brightNow = 1, lastMinute = new Date().getMinutes(), dark = false, lastOnset = 0, lastSecond = 0, bigGalleryAt = null;
let breathPhase = 0, night = nightFactor(), lightningT = 10;
let fpsT = 0, fpsN = 0, fps = 0;

function tri(){ gl.drawArrays(gl.TRIANGLES, 0, 3); }

// ---------- frame timing ----------
// Always, cheaply: the gap between frames and the JS time of each, for the screen report's perf.
// On request (glassd POST /api/display {"t":"perf", ...}, see startPerf): a timed run that can
// finish the GPU after each pass to time it (gpu:true; this slows the frame itself), and can turn
// the glow or the crisp words off, or draw a fraction of the particles, to see what each costs.
const perf = {gaps: [], js: [], prev: 0, run: null, result: null, mark: 0, opts: {bloom: true, ink: true, draw: 1, glow: 'splat'}};
// during a run, the JS time of each section of the frame, so the slow frames can be taken apart
function jsMark(name){
  const run = perf.run;
  if (!run || !perf.inFrame) return;
  const t = performance.now();
  run.cur[name] = (run.cur[name] || 0) + t - perf.jsAt;
  perf.jsAt = t;
}
function perfMark(name){
  jsMark(name);
  const run = perf.run;
  if (!run || !run.gpu) return;
  gl.finish();
  const t = performance.now();
  run.sum[name] = (run.sum[name] || 0) + t - perf.mark;
  perf.mark = t;
}
const pct = (xs, p) => { if (!xs.length) return null; const s = [...xs].sort((a, b) => a - b); return +s[Math.min(s.length - 1, Math.floor(s.length * p))].toFixed(1); };
// during a run, how long the page spent on each kind of message from glassd, between frames
function perfMessage(kind, ms){
  const run = perf.run;
  if (!run) return;
  const m = run.messages[kind] ||= {n: 0, ms: 0, max: 0};
  m.n++; m.ms += ms; m.max = Math.max(m.max, ms);
  run.between[kind] = (run.between[kind] || 0) + 1;
}
// during a run, Chromium's long animation frames: where a slow frame's time went, including the
// style, layout and paint the page's DOM costs (crisp words, captions, the gesture hand), which
// the JS timings above can't see
let loafObserver = null;
function watchLongFrames(){
  if (loafObserver || typeof PerformanceObserver !== 'function'
      || !PerformanceObserver.supportedEntryTypes?.includes('long-animation-frame')) return;
  loafObserver = new PerformanceObserver(list => {
    const run = perf.run;
    if (!run) return;
    for (const e of list.getEntries()){
      const end = e.startTime + e.duration;
      const scripts = (e.scripts || []).filter(x => x.duration >= 2).map(x =>
        `${x.invoker || x.invokerType}${x.sourceFunctionName ? ' ' + x.sourceFunctionName : ''} ${x.duration.toFixed(0)}`).slice(0, 4);
      run.loaf.push({ms: +e.duration.toFixed(1), blocking: +(e.blockingDuration || 0).toFixed(1),
        work: +((e.renderStart || end) - e.startTime).toFixed(1),
        render: e.renderStart ? +((e.styleAndLayoutStart || end) - e.renderStart).toFixed(1) : 0,
        style_layout: e.styleAndLayoutStart ? +(end - e.styleAndLayoutStart).toFixed(1) : 0, scripts});
      run.loafCount++;
    }
    run.loaf.sort((a, b) => b.ms - a.ms); run.loaf.length = Math.min(run.loaf.length, 8);
  });
  loafObserver.observe({type: 'long-animation-frame', buffered: false});
}
function startPerf(m){
  watchLongFrames();
  const seconds = Math.min(Math.max(+m.seconds || 5, 1), 30);
  perf.opts = {bloom: m.bloom !== false, ink: m.ink !== false, draw: Math.min(Math.max(+m.draw || 1, 0.05), 1),
               glow: m.glow === 'scene' ? 'scene' : 'splat'};
  perf.run = {gpu: !!m.gpu, until: performance.now() + seconds * 1000, seconds, frames: 0, gaps: [], js: [], sum: {}, cur: {}, slow: [], late: [], messages: {}, loaf: [], loafCount: 0,
    between: {}, heap: heapMB(), gcs: 0, gcMB: 0,
    opts: {...perf.opts, gpu: !!m.gpu}};
}
// the JS heap (Chromium's coarse performance.memory): a drop between frames is a garbage collection
const heapMB = () => (performance.memory ? performance.memory.usedJSHeapSize / 1048576 : 0);
function perfFrame(now, started){
  const gap = perf.prev ? now - perf.prev : 0, js = performance.now() - started;
  perf.prev = now;
  if (gap){ perf.gaps.push(gap); perf.js.push(js); }
  if (perf.gaps.length > 240){ perf.gaps.splice(0, perf.gaps.length - 240); perf.js.splice(0, perf.js.length - 240); }
  const run = perf.run;
  if (!run) return;
  run.frames++;
  if (gap) { run.gaps.push(gap); run.js.push(js); }
  const heap = heapMB(), freed = run.heap - heap;
  run.heap = heap;
  if (freed > 0.5){ run.gcs++; run.gcMB += freed; }
  // a slow frame and what took its time; and how long the page was busy between frames
  if (js > 8){
    const parts = Object.fromEntries(Object.entries(run.cur).filter(([, v]) => v >= 0.5).map(([k, v]) => [k, +v.toFixed(1)]));
    run.slow.push({js: +js.toFixed(1), gap: +gap.toFixed(1), ...parts});
    run.slow.sort((a, b) => b.js - a.js); run.slow.length = Math.min(run.slow.length, 8);
  }
  // a late frame (more than one refresh since the last) and what this frame and the page did
  if (gap > 25){
    const parts = Object.fromEntries(Object.entries(run.cur).filter(([, v]) => v >= 0.5).map(([k, v]) => [k, +v.toFixed(1)]));
    run.late.push({gap: +gap.toFixed(1), js: +js.toFixed(1), ...parts,
      freed_mb: freed > 0.5 ? +freed.toFixed(1) : undefined, msgs: {...run.between}});
    run.late.sort((a, b) => b.gap - a.gap); run.late.length = Math.min(run.late.length, 8);
  }
  run.cur = {}; run.between = {};
  if (now >= run.until){
    const n = Math.max(1, run.frames), passes = {};
    for (const [k, v] of Object.entries(run.sum)) passes[k] = +(v / n).toFixed(2);
    perf.result = {at: new Date().toISOString(), ...run.opts, seconds: run.seconds, frames: run.frames,
      fps: +(1000 / (pct(run.gaps, 0.5) || 1000)).toFixed(1), gap_p50: pct(run.gaps, 0.5), gap_p95: pct(run.gaps, 0.95),
      js_p50: pct(run.js, 0.5), js_p95: pct(run.js, 0.95), passes_ms: run.gpu ? passes : undefined,
      mean_fps: +(run.gaps.length * 1000 / run.gaps.reduce((a, b) => a + b, 0)).toFixed(1),
      // frames by how many 60 Hz refreshes they took: 1 is on time
      vsyncs: run.gaps.reduce((h, g) => { const k = Math.min(4, Math.max(1, Math.round(g / 16.67))); h[k] = (h[k] || 0) + 1; return h; }, {}),
      slow: run.slow, late: run.late, heap_mb: +heap.toFixed(1), gcs: run.gcs, gc_mb: +run.gcMB.toFixed(1), long_frames: run.loafCount, longest: run.loaf,
      messages: Object.fromEntries(Object.entries(run.messages).map(([k, v]) => [k, {n: v.n, ms: +v.ms.toFixed(1), max: +v.max.toFixed(1)}]))};
    perf.run = null;
    perf.opts = {bloom: true, ink: true, draw: 1, glow: 'splat'};
    screenReportAt = -Infinity;
  }
}
function perfReport(){
  return {fps: +(1000 / (pct(perf.gaps, 0.5) || 1000)).toFixed(1), gap_p50: pct(perf.gaps, 0.5), gap_p95: pct(perf.gaps, 0.95),
    js_p50: pct(perf.js, 0.5), js_p95: pct(perf.js, 0.95), particles: N, size: [W, H], dpr: DPR, bloom: BLOOM,
    running: perf.run ? perf.run.opts : null, last_run: perf.result,
    // how loud the video's wisps hear it, and how fast they run with it
    stream: {level: +stream.level.toFixed(2), rate: +stream.rate.toFixed(2), source: stream.source}};
}

// The video's wisps stream off its edges as fast as it's loud (flag 8): how far they've gone. The
// loudness is the room's, from the mic (the speakers don't share their audio), scaled to its own
// recent loudest above its own recent floor.
const stream = {t: 0, rate: 0.05, ref: 0.05, floor: 0, level: 0};
function streamStep(dt){
  let level = 0;
  // the video's own soundtrack when the page can hear it, else the room's mic
  const own = window.glassVideo && glassVideo.active() ? glassVideo.level() : null;
  stream.source = own != null ? 'video' : live.mic && performance.now() - live.at < 500 ? 'mic' : 'none';
  if (stream.source !== 'none'){
    const e = own != null ? own : Math.max(0, +live.mic.lvl || 0);
    stream.floor = e < stream.floor ? e : stream.floor + (e - stream.floor) * dt * 0.05;
    stream.ref = Math.max(e, stream.floor + 0.02, stream.ref * Math.exp(-dt / 6));
    level = Math.min(1, Math.max(0, (e - stream.floor) / (stream.ref - stream.floor)));
  }
  stream.level += (level - stream.level) * Math.min(1, dt * 6);
  // runs per second: a slow drift in a quiet scene, a gush when it's loud
  stream.rate += (0.06 + 0.7 * level - stream.rate) * Math.min(1, dt * 4);
  stream.t = (stream.t + stream.rate * dt) % 1000;
  return stream.t;
}

let lastLayoutCheck = -Infinity;   // see tick
function frame(now){
  const started = performance.now();
  perf.jsAt = started;
  perf.inFrame = true;
  if (perf.run?.gpu){ gl.finish(); perf.mark = performance.now(); }
  tick(now);
  jsMark('report');
  perf.inFrame = false;
  perfFrame(now, started);
  requestAnimationFrame(frame);
}
// one simulation step and draw at time `now` (ms)
function tick(now){
  const dtReal = Math.min(Math.max((now - last) / 1000, 0), 0.1); last = now;
  const dt = Math.min(dtReal, 1 / 30);
  if (cur === 'widget_catalog') stepCatalog(now, dtReal);
  stepLift(dt);
  tAll += dt; sceneT += cur === 'ghost' ? dtReal : dt; transT += dt;
  const P = PHYS[cur];
  rotNow += (P.rot - rotNow) * Math.min(1, dt * 2.5); angle += rotNow * dt;
  const orb = cur === 'listen' || cur === 'speak';
  const dockActive = stage.dock;
  pulseAmt += (((orb || (dockActive && ['listen','speak'].includes(stage.state))) ? 1 : 0) - pulseAmt) * Math.min(1, dt * 6);
  const A = liveAudio(dt);
  if (audioDirty){
    gl.bindTexture(gl.TEXTURE_2D, audioTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, AUDIO_W, 4, gl.RED, gl.UNSIGNED_BYTE, audioBytes);
    audioDirty = false;
  }
  // with glassd connected the orb follows real sound; otherwise it fakes a voice
  const drive = A ? A.lvl : 0.35 + 0.65 * Math.abs(Math.sin(tAll * 8.3) * Math.sin(tAll * 2.7 + 0.8));
  const pulse = pulseAmt * (0.28 * drive + (holidayLook === 'valentines' ? 0.22 * heartbeat(tAll) : 0));
  // the orb scenes get the full treatment; everywhere else only a little glow and kick
  const bassPush = A ? pulseAmt * A.bass : 0;          // the whole cloud swells on low end
  const ripple = A ? pulseAmt * A.mid : 0;             // rings run outward through the shells with the voice
  const glow = A ? A.lvl * (0.1 + 0.2 * pulseAmt) : 0;   // more than this blows the orb out to a flat disc
  const glintRate = A ? A.treb : 0;                    // sibilance throws sparkles
  let onset = 0;
  if (A && A.onset > 0.2 && tAll - lastOnset > 0.12){ // a sharp attack shoves particles outward, springs pull them back
    onset = (0.3 + A.onset * 1.4) * (0.3 + 0.7 * pulseAmt);
    lastOnset = tAll;
  }
  // hold the new scene's clock while snapping; release with a blast and restart the staggered settle
  blast = 0;
  if (snapT > 0){
    snapT -= dt; sceneT = 0; transT = 0;
    if (snapT <= 0) blast = 3.2;
  }
  // a slow shared swell; slower still on the resting clock
  breathPhase += dt * Math.PI * 2 / (cur === 'ambient' ? 7.0 : 4.8);
  const breath = 0.5 - 0.5 * Math.cos(breathPhase);
  if (auto && sceneT > DUR[cur]) next();
  jsMark('step');
  glitchStep(dt);
  fxStep(dt);
  inkStep(dt, P);
  holidayStep(dt);
  jsMark('fx');
  const sky = skyField();
  if (cur === 'ambient' && sky.lightning && (lightningT -= dt) <= 0){   // a storm: the odd flash of lightning
    G.flickT = 0.08; setTimeout(() => { G.flickT = 0.06; }, 140);
    lightningT = 8 + rnd() * 17;
  }
  brightNow += ((P.bright ?? 1) - brightNow) * Math.min(1, dt * 1.5);
  const minute = new Date().getMinutes();
  if (minute !== lastMinute){ lastMinute = minute; if (CLOCKED.has(cur)) uploadScene(true); }
  const second = Math.floor(Date.now() / 1000);
  if (second !== lastSecond){
    lastSecond = second;
    night = nightFactor();
    if (cur === 'widget'){
      const big = bigWidget();
      if (big?.kind === 'countdown') renderBig();
      // a gallery turns to its next picture
      else if (big?.kind === 'gallery'){
        const k = GlassWidgets.galleryAt(big, Date.now())?.k;
        if (k !== bigGalleryAt) renderBig();
      }
    }
    // the rotation view: land the next widget when its turn is up; an empty sweep closes the view
    if (cur === 'widget' && bigRotOn){
      bigRot = bigRotateNext(bigRotateIds(Date.now()), bigRot, Date.now());
      if (!bigRot.id){ bigRotOn = false; stage.dismiss(); refreshStage(); }
      else if (bigRot.id !== bigTarget){ bigTarget = bigRot.id; bigLast = null; renderBig(); uploadScene(false); }
    }
    // a long inbox turns a screenful every 14 s
    if (cur === 'notes' && notesPages > 1 && second % 14 === 0){ notesPage = (notesPage + 1) % notesPages; uploadScene(true); }
    if (cur === 'timer'){
      if (layoutTimer(false)) uploadTargets();
      else uploadScene(true);   // the shape of the text changed (10:00 -> 9:59, label, done)
    }
  }
  // widgets come and go as timers start and end, weather is asked for, or one becomes the main element.
  // Checked ten times a second, not every frame: each check re-lays out the widgets and compares
  // their data, which cost the Pi more than the swarm. Messages still sync at once when they arrive.
  jsMark('second');
  if (now - lastLayoutCheck >= 100 || now < lastLayoutCheck){
    lastLayoutCheck = now;
    refreshStage();
    jsMark('stage');
    const moved = syncWidgets() | syncConversationDock();
    jsMark('widgets');
    if (moved){ uploadTargets(); jsMark('targets'); }
    syncArt();
    jsMark('art');
  }
  stepNowPlaying(tAll);
  jsMark('music');
  if (cur === 'widget_layout' && second !== lastSlotMapSecond) {
    lastSlotMapSecond = second;
    renderSlotMap();
  }
  ambientTip(now);
  // the DOM's words keep pace with the swarm's brightness, shiver and flicker
  crispSync();
  jsMark('crisp');
  // off, faded and gone: stop simulating and drawing until the scene changes (saves the Pi's GPU)
  if (cur === 'off' && transT > 4 && brightNow < 0.01){
    if (!dark){
      gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, W, H);
      gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
      dark = true;
    }
    scheduleReport(now);
    return;
  }
  dark = false;

  perfMark('prep');   // everything before the GPU passes: JS, texture and target uploads
  // 1. simulation
  const src = sim[ping], dst = sim[1 - ping];
  gl.bindFramebuffer(gl.FRAMEBUFFER, dst.fbo);
  gl.viewport(0, 0, TEX, TEX);
  gl.disable(gl.BLEND);
  gl.useProgram(pUpd);
  bindTex(0, src.pos, pUpd, 'uPos'); bindTex(1, src.vel, pUpd, 'uVel'); bindTex(2, targetTex, pUpd, 'uTarget');
  bindTex(3, audioTex, pUpd, 'uAudio'); f1(pUpd, 'uAudioRow', A && A.src === 'voice' ? 2 : 0); f1(pUpd, 'uScope', A ? (dockActive ? 1 : pulseAmt) * A.lvl : 0);
  i1(pUpd, 'uTexW', TEX);
  f1(pUpd, 'uDt', dt); f1(pUpd, 'uTime', tAll); f1(pUpd, 'uTrans', transT);
  // bass stirs the flow, treble adds shimmer; crisp text scales both way down in the shader
  const turb = P.turb * (1 + (A ? A.bass * 1.8 : 0)) * (0.6 + 0.4 * night), jit = P.jit * (1 + (A ? A.treb * 1.5 : 0));
  f1(pUpd, 'uSpring', P.spring); f1(pUpd, 'uDamp', P.damp); f1(pUpd, 'uTurb', turb);
  if (cur === 'ghost'){
    const pose = ghostStep(sceneT, dt, stage.state, A?.lvl ?? 0, !live.on);
    gl.uniformMatrix4fv(L(pUpd,'uBones[0]'),false,ghostArms(sceneT,pose));
    gl.uniform4fv(L(pUpd,'uMouth'),ghostMouth(live.on ? performance.now() : sceneT*1000,pose.voice,!live.on));
    f4(pUpd, 'uGhost', pose.listen, pose.think, pose.voice, pose.phase);
    f4(pUpd, 'uExpression', pose.gaze, pose.brow, pose.smile, pose.chest);
    f1(pUpd, 'uInhale', pose.inhale);
    f4(pUpd, 'uHead', pose.yaw, pose.pitch, pose.tilt, pose.blink);
  }
  f1(pUpd, 'uBurst', P.burst); f1(pUpd, 'uJit', jit); f1(pUpd, 'uAngle', angle); f1(pUpd, 'uPulse', pulse);
  f1(pUpd, 'uStarStart', END);
  f4(pUpd, 'uKick', G.kick[0], G.kick[1], G.kick[2], G.kick[3]);
  f1(pUpd, 'uBreath', breath); f1(pUpd, 'uSnap', snapT > 0 ? 1 : 0); f1(pUpd, 'uBlast', blast);
  f1(pUpd, 'uBassPush', bassPush); f1(pUpd, 'uRipple', ripple); f1(pUpd, 'uOnset', onset);
  f1(pUpd, 'uTimerFrac', timerFrac());
  f1(pUpd, 'uFxStart', FX_START); f1(pUpd, 'uFxEnd', FX_START + FX_N);
  f2(pUpd, 'uFxSpring', fx[0].spring, fx[1].spring); f2(pUpd, 'uFxDamp', fx[0].damp, fx[1].damp);
  f1(pUpd, 'uAspect', aspect);
  f1(pUpd, 'uSecond', (Date.now() % 60000) / 60000 * Math.PI * 2);
  f1(pUpd, 'uWobble', wobble); f1(pUpd, 'uThinkPhase', thinkPhase); f1(pUpd, 'uThinkOpen', thinkOpen);
  f1(pUpd, 'uCollapse', collapse); f1(pUpd, 'uLift', lift);
  f1(pUpd, 'uDriftTurb', sky.turb);
  f1(pUpd, 'uStream', streamStep(dt));
  f1(pUpd, 'uStreamLevel', stream.level);
  f2(pUpd, 'uHoliRange', HOLI_START, HOLI_START + HOLI_N);
  tri();
  ping = 1 - ping;
  const cs = sim[ping];
  perfMark('sim');
  const bloomOn = BLOOM && perf.opts.bloom;

  // 2. draw particles (and the page's video): straight onto the screen, and for the glow once
  // more, as splats, into a quarter-size buffer that is blurred and laid over them. (The old glow,
  // still here to compare against, drew everything into a full-size copy, shrank that, and copied
  // it to the screen: every pixel written twice a frame.)
  const sceneGlow = bloomOn && perf.opts.glow === 'scene';
  // the video glassd plays in the page: full screen in its scene, else in its widget's place
  const vr = videoRect();
  vidAmt += ((vr ? 1 : 0) - vidAmt) * Math.min(1, dt * 2.5);
  // a holiday look fades with the glass going dark, and steps aside for a full-screen video
  holiOn += ((holidayLook && cur !== 'off' && cur !== 'video' ? 1 : 0) - holiOn) * Math.min(1, dt * 1.5);
  const vidOn = !!vr && vidAmt > 0.003 && uploadVideo();
  placeSubs(vidOn ? vr : null);
  const count = perf.opts.draw < 1 ? Math.floor(N * perf.opts.draw) : N;
  // The glow is blurred over many pixels, so its pass draws only every GLOW_STRIDE-th particle,
  // each that many times as bright: the same light, a quarter of the work (the particles' vertex
  // work is what the Pi's GPU runs short of once the panel isn't turned).
  const GLOW_STRIDE = 4;
  const paint = (fb, w, h, splat) => {
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE);
    // the video's picture is drawn only once, crisp: laid into the glow too, its own blur was added
    // back over it and blew its bright parts out to white. Only the particles glow.
    if (vidOn && !splat){
      gl.useProgram(pFeed);
      f1(pFeed, 'uAspect', aspect); f1(pFeed, 'uFeed', vidAmt);
      f4(pFeed, 'uRect', vr[0], vr[1], vr[2], vr[3]);
      bindTex(5, videoTex, pFeed, 'uVideo');
      tri();
    }
    gl.useProgram(pPts);
    if (vidOn){ bindTex(5, videoTex, pPts, 'uVideo'); f4(pPts, 'uVidRect', vr[0], vr[1], vr[2], vr[3]); }
    f1(pPts, 'uVidOn', vidOn ? 1 : 0);
    bindTex(0, cs.pos, pPts, 'uPos'); bindTex(1, cs.vel, pPts, 'uVel');
    i1(pPts, 'uTexW', TEX);
    // Dots are sized against the canvas, not the pixel grid: the 2.6 px of a 768-high window is 6.5 px
    // on the mirror's 1920, where the same swarm covers over six times the area. Held at 2.6 device px
    // the letters never overlap into ink on the panel — they stay a dusting. DPR is already inside H.
    // Widget swarm is the exception (uPxW): its marks trace strokes tuned thin, and a wider dot smears
    // a sparkline into a bar. It keeps the old view-sized dot.
    f1(pPts, 'uAspect', aspect); f1(pPts, 'uPx', 2.6 * H / 768); f1(pPts, 'uPxW', 2.6 * DPR); f1(pPts, 'uStarStart', END);
    f1(pPts, 'uQuiv', G.quivT > 0 ? G.quivA : 0); f1(pPts, 'uSeed', (tAll * 60) % 1000); f1(pPts, 'uFlick', G.flick);
    f2(pPts, 'uShake', G.shake[0], G.shake[1]);
    f1(pPts, 'uTime', tAll); f1(pPts, 'uBreath', breath); f1(pPts, 'uBright', brightNow * night);
    f2(pPts, 'uFxRange', FX_START, FX_START + FX_N);
    f2(pPts, 'uFxAlpha', cur === 'off' ? 0 : fx[0].alpha, cur === 'off' ? 0 : fx[1].alpha);
    f1(pPts, 'uWidgetFloor', 0.95 * (0.6 + 0.4 * night)); f1(pPts, 'uBreathAmt', cur === 'ambient' ? 0.45 : 0.16);
    f2(pPts, 'uWidgetRange', cur === 'off' ? 0 : WIDGET_START, cur === 'off' ? 0 : END);
    f1(pPts, 'uGlow', glow); f1(pPts, 'uGlintRate', glintRate);
    gl.uniform3fv(L(pPts, 'uPalette'), PALETTE_FLAT);
    f2(pPts, 'uHoliRange', HOLI_START, HOLI_START + HOLI_N); f1(pPts, 'uHoliOn', holiOn);
    f3(pPts, 'uHoliBulbs', holiBulbs[0], holiBulbs[1], holiBulbs[2]);
    f1(pPts, 'uSplat', splat);
    const stride = splat ? GLOW_STRIDE : 1;
    i1(pPts, 'uStride', stride);
    gl.drawArrays(gl.POINTS, 0, Math.floor(count / stride));
    gl.disable(gl.BLEND);
  };
  if (bloomOn && !sceneGlow) paint(blurA.f, bw, bh, bw / W);
  paint(sceneGlow ? sceneTarget() : null, W, H, 0);
  perfMark('points');

  // 3. bloom
  if (bloomOn){
    if (sceneGlow){
      gl.useProgram(pDown);
      gl.bindFramebuffer(gl.FRAMEBUFFER, blurA.f); gl.viewport(0, 0, bw, bh);
      bindTex(0, sceneTex, pDown, 'uTex'); f2(pDown, 'uTexel', 1 / W, 1 / H); tri();
    }
    gl.useProgram(pBlur);
    gl.viewport(0, 0, bw, bh);
    for (let i = 0; i < 2; i++){
      gl.bindFramebuffer(gl.FRAMEBUFFER, blurB.f);
      bindTex(0, blurA.t, pBlur, 'uTex'); f2(pBlur, 'uDir', 1.6 / bw, 0); tri();
      gl.bindFramebuffer(gl.FRAMEBUFFER, blurA.f);
      bindTex(0, blurB.t, pBlur, 'uTex'); f2(pBlur, 'uDir', 0, 1.6 / bh); tri();
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, W, H);
    if (sceneGlow){
      gl.useProgram(pComp);
      bindTex(0, sceneTex, pComp, 'uScene'); bindTex(1, blurA.t, pComp, 'uBloom'); f1(pComp, 'uAmt', 1.15); tri();
    } else {
      gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE);
      gl.useProgram(pGlow);
      bindTex(0, blurA.t, pGlow, 'uBloom'); f1(pGlow, 'uAmt', 1.15); tri();
      gl.disable(gl.BLEND);
    }
  }
  perfMark('bloom');

  // 4. the crisp words, last, but inside the picture: the same space, the same field, the same
  // shiver, pop and flicker as the particles they are spelled out of, and their brightness
  if (INK_GL && perf.opts.ink && inkTex && inkCount && INK.a > 0.004){
    gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, W, H);
    gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(pInk);
    bindTex(0, inkTex, pInk, 'uInk');
    f1(pInk, 'uAspect', aspect); f1(pInk, 'uTime', tAll); f1(pInk, 'uBreath', breath);
    f1(pInk, 'uTurb', turb); f1(pInk, 'uWarp', WARP); f1(pInk, 'uWander', INK.wander);
    f2(pInk, 'uShake', G.shake[0], G.shake[1]);
    gl.uniform3f(L(pInk, 'uQuiv'), G.quivDir[0], G.quivDir[1], G.quivT > 0 ? G.quivA * 0.25 * WARP : 0);
    f4(pInk, 'uKick', G.kick[0], G.kick[1], G.kick[2], G.kick[3]);
    f1(pInk, 'uKickK', 0.75 * INK.kick / P.damp);
    f1(pInk, 'uInkA', INK.a); f1(pInk, 'uGain', inkBright() * G.flick);
    gl.bindVertexArray(inkVao); gl.drawArrays(gl.TRIANGLES, 0, INK_TRIS); gl.bindVertexArray(EMPTY);
    gl.disable(gl.BLEND);
  }

  // counted always: the debug widget shows it (gesture.js), the ?debug=1 HUD too
  fpsT += dtReal; fpsN++;
  if (fpsT > 0.5){
    fps = fpsN / fpsT; fpsT = 0; fpsN = 0;
    if (DEBUG) hud.textContent = `${fps.toFixed(0)} fps · ${N.toLocaleString()} particles · ${W}x${H} · ${cur}` + (live.on ? ` · live · snd ${live.s.lvl.toFixed(2)} b${live.s.bass.toFixed(2)} m${live.s.mid.toFixed(2)} t${live.s.treb.toFixed(2)}${live.caption ? '\n' + live.caption : ''}` : '');
  }
  perfMark('ink');
  scheduleReport(now);
}

if (!DEBUG && !KIOSK){
  hud.textContent = 'space / tap: next scene   1-9 0: jump   a: auto   g: glitch';
  setTimeout(() => { hud.style.opacity = '0'; }, 5000);
}
window.__mirror = {goIdx, setScene, glitch, setAuto: v => { auto = v; }, get scene(){ return cur; }, get fps(){ return fps; }, get live(){ return live; }, feed: m => handleLive(m), get fx(){ return fx.map(c => ({running: !!c.e, alpha: c.alpha, t: c.e && c.e.t})); },
  // testing: the crisp words' own state, as the frame loop sees it
  get ink(){ return {a: +INK.a.toFixed(2), fly: +INK.fly.toFixed(2), wander: +INK.wander.toFixed(4),
                     bright: +inkBright().toFixed(2), settle: +transT.toFixed(2), snap: +snapT.toFixed(2),
                     quiv: +G.quivA.toFixed(4)}; },
  // testing: which widget is in each slot, at what size
  get slots(){ return [...widgetState.slots].filter(([, e]) => e.id).map(([slot, e]) => ({slot, id: e.id, kind: e.widget.kind, size: e.widget.size, tier: e.widget.tier})); },
  // testing: run `seconds` of simulation now, in 60 Hz steps (animation can't be trusted in a background tab)
  advance: seconds => { for (let k = 0; k < Math.round(seconds * 60); k++) tick(last + 1000 / 60); }};

// The screen report (6-10 ms on the Pi: the catalog, the rendered text) waits for the idle time
// after a frame rather than running inside one, where it made that frame late once a second.
let reportPending = false;
function scheduleReport(now){
  if (reportPending || now - screenReportAt < 1000) return;
  reportPending = true;
  const run = () => { reportPending = false; reportScreen(performance.now()); };
  if (typeof requestIdleCallback === 'function') requestIdleCallback(run, {timeout: 1000}); else setTimeout(run, 0);
}
function reportScreen(now){
  // full-screen views that draw no corner or shelf widgets: one he put in a corner is still there,
  // just covered, and shows when the view closes (she said it "hasn't moved" over the layout map)
  const COVERING_VIEWS = {widget_layout:'layout map', weather_week:'forecast', wiki:'article', picture:'picture',
    widget_catalog:'widget list', notes:'notes', widget:'full-screen widget'};
  if(!displaySocket || displaySocket.readyState!==1 || !live.on || now-screenReportAt<1000) return;
  const widgetNames = new Map(widgetCatalog.map(({id,name})=>[id,name]));
  const rendered=[...widgetState.slots.values()].filter(s=>s.id && s.widget).map(s=>({
    id:s.widget.id,name:widgetNames.get(s.widget.id),kind:s.widget.kind,slot:s.widget.slot,settled:!s.targetAt || Date.now()-s.targetAt>=1200,label:s.widget.data.label || s.widget.data.headline,
    text:widgetState.renderedText.get(s.widget.id) || [],
    geometry:widgetGeometry(s.widget.slot), preview:false
  }));
  const present=new Set(rendered.map(w=>w.id));
  const potential=GlassWidgets.catalog(widgetInputs('ambient'),Date.now());
  const report={probe:pendingScreenProbe,scene:cur,holiday:typeof holidayLook==='undefined' ? null : holidayLook,conversation:live.state,content:stage.content,dock:stage.dock,center:center.toJSON(),
    visible:document.visibilityState==='visible',renderer_ok:!gl.isContextLost(),kiosk:KIOSK,settled:transT>1.4,
    viewport:{width:W,height:H},perf:typeof perfReport==='function' ? perfReport() : null,widgets:cur==='off' ? [] : rendered,
    camera_preview:!cameraPreview.hidden && cameraPreview.complete && cameraPreview.naturalWidth > 0,
    video:window.glassVideo ? glassVideo.describe() : null,
    web:web.url ? {title:web.title,url:web.url,loaded:web.loaded} : null,
    omitted:potential.filter(w=>!present.has(w.id)).map(w=>({id:w.id,
      reason:cur==='off' ? 'screen off' : widgetPreferences[w.id]?.hidden ? 'hidden' : w.example ? 'no current data'
        : cur===w.id.split('/')[1] || (cur==='weather_week' && w.id==='local/forecast') ? 'shown full screen'
        : COVERING_VIEWS[cur] ? `covered by the ${COVERING_VIEWS[cur]}` : widgetScheduler.reasons.get(w.id) || 'not selected by scheduler'}))};
  displaySocket.send(JSON.stringify({t:'screen_report',report}));screenReportAt=now;pendingScreenProbe=null;
}
