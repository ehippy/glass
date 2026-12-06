// Records pixels.html to video frames in headless Chrome, on virtual time: the page's clock, timers,
// animation frames and CSS animations only move when the recorder steps them, so capture can run
// slower than real time and the video still plays at true speed.
// usage: node tools/record.mjs <story.json> <framesdir>      then: swift tools/frames2mp4.swift <framesdir> <out.mp4> <fps>
//
// story: {url, fps, seconds, width, height, preroll?, frame?, events: [{at, js}]}
//   url      the page (use ?live=0 so glassd's own state stays out of it)
//   preroll  seconds simulated before the first frame (to settle), default 3
//   frame    JS run every frame with `t` (seconds into the video) in scope, e.g. fake audio levels
//   events   JS run once at `at` seconds (feed messages through __mirror.feed)
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [storyFile, out] = process.argv.slice(2);
const story = JSON.parse(readFileSync(storyFile, 'utf8'));
const fps = story.fps || 30, dt = 1 / fps, frames = Math.round(story.seconds * fps);
mkdirSync(out, {recursive: true});

// Virtual time, installed before the page's own scripts run.
const SHIM = `(() => {
  const realNow = Date.now.bind(Date), realPerf = performance.now.bind(performance);
  const base = realNow(), perfBase = realPerf(), RealDate = Date;
  const vt = window.__vt = {t: 0, timers: [], seq: 0, seen: new WeakSet()};
  const ms = () => vt.t * 1000;
  class VDate extends RealDate {
    constructor(...a){ super(...(a.length ? a : [base + ms()])); }
    static now(){ return base + ms(); }
  }
  window.Date = VDate;
  performance.now = () => perfBase + ms();
  window.setTimeout = (fn, wait = 0, ...args) => { const id = ++vt.seq; vt.timers.push({id, at: ms() + Math.max(0, +wait || 0), fn, args}); return id; };
  window.setInterval = (fn, wait = 0, ...args) => {
    const id = ++vt.seq, every = Math.max(1, +wait || 0);
    const again = () => vt.timers.push({id, at: ms() + every, fn: () => { again(); fn(...args); }, args: []});
    again(); return id;
  };
  window.clearTimeout = window.clearInterval = id => { vt.timers = vt.timers.filter(x => x.id !== id); };
  window.requestAnimationFrame = () => 0;     // frames come from __mirror.advance, one per step
  vt.step = s => {
    const end = (vt.t + s) * 1000;
    for (;;){
      vt.timers.sort((a, b) => a.at - b.at);
      const next = vt.timers[0];
      if (!next || next.at > end) break;
      vt.timers.shift(); vt.t = Math.max(vt.t, next.at / 1000);
      try { if (typeof next.fn === 'function') next.fn(...next.args); } catch (e){ console.error(e); }
    }
    vt.t = end / 1000;
    // CSS transitions and animations: held, then moved along by the same step
    for (const a of document.getAnimations()){
      if (!vt.seen.has(a)){ vt.seen.add(a); a.pause(); a.currentTime = 0; }
      const endTime = a.effect ? a.effect.getComputedTiming().endTime : Infinity;
      const at = (a.currentTime || 0) + s * 1000;
      if (Number.isFinite(endTime) && at >= endTime) a.finish(); else a.currentTime = at;
    }
  };
})();`;

const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [
  '--headless=new', '--remote-debugging-port=9334', `--window-size=${story.width},${story.height}`, '--no-first-run',
  '--use-angle=metal', '--enable-unsafe-swiftshader', '--hide-scrollbars', `--user-data-dir=${mkdtempSync(join(tmpdir(), 'record-'))}`, 'about:blank'], {stdio: 'ignore'});
const sleep = ms => new Promise(r => setTimeout(r, ms));
let target;
for (let i = 0; i < 50 && !target; i++){ await sleep(200); try { target = (await (await fetch('http://127.0.0.1:9334/json/list')).json()).find(t => t.type === 'page'); } catch {} }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let id = 0; const pending = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); if (pending.has(m.id)){ pending.get(m.id)(m); pending.delete(m.id); } };
const send = (method, params = {}) => new Promise(r => { pending.set(++id, r); ws.send(JSON.stringify({id, method, params})); });
const run = async expression => {
  const r = await send('Runtime.evaluate', {expression, returnByValue: true});
  if (r.result.exceptionDetails) console.log('ERR', expression.slice(0, 70), r.result.exceptionDetails.exception?.description?.split('\n')[0]);
};

await send('Page.enable'); await send('Runtime.enable');
await send('Emulation.setDeviceMetricsOverride', {width: story.width, height: story.height, deviceScaleFactor: 1, mobile: false});
await send('Page.addScriptToEvaluateOnNewDocument', {source: SHIM});
await send('Page.navigate', {url: story.url});
await sleep(3000);    // load: the icon sprite and the page's own setup (network, not virtual)
await run(`document.getElementById('startup')?.classList.remove('run')`);

const step = async t => {
  for (const ev of story.events.filter(e => e.at <= t + 1e-6 && !e.done)){ ev.done = true; await run(ev.js); }
  if (story.frame) await run(`(t => { ${story.frame} })(${t})`);
  await run(`__vt.step(${dt}); __mirror.advance(${dt})`);
};
const preroll = story.preroll ?? 3;
for (let k = 0; k < preroll * fps; k++) await step(-preroll + k * dt);
const started = Date.now();
for (let f = 0; f < frames; f++){
  await step(f * dt);
  const shot = await send('Page.captureScreenshot', {format: 'jpeg', quality: 92});
  writeFileSync(join(out, `f${String(f).padStart(5, '0')}.jpg`), Buffer.from(shot.result.data, 'base64'));
  if (f % fps === 0) process.stdout.write(`\r${(f / fps).toFixed(0)}s / ${story.seconds}s`);
}
console.log(`\n${frames} frames in ${((Date.now() - started) / 1000).toFixed(0)}s`);
ws.close(); chrome.kill();
