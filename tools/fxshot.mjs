// Drives pixels.html in headless Chrome over CDP: runs JS steps, saves screenshots.
// usage: node tools/fxshot.mjs <url> <steps.json> <outdir>
// Steps are {wait?, js?, shot?}: wait ms of real time (CSS transitions), JS to evaluate in the page
// (use __mirror.feed and __mirror.advance), then optionally a screenshot named <shot>.png. macOS Chrome path; serve the repo first.
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const [url, stepsFile, out] = process.argv.slice(2);
const steps = JSON.parse(readFileSync(stepsFile, 'utf8'));
// CHROME points it at another build (Playwright's Chromium, a Canary, a Linux box's chromium);
// without it, the macOS system Chrome.
const chrome = spawn(process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [
  '--headless=new', '--remote-debugging-port=9333', '--window-size=432,768', '--no-first-run',
  '--use-angle=metal', '--enable-unsafe-swiftshader', `--user-data-dir=${mkdtempSync(join(tmpdir(), 'fxshot-'))}`, 'about:blank'], {stdio: 'ignore'});
const sleep = ms => new Promise(r => setTimeout(r, ms));
let target;
for (let i = 0; i < 50 && !target; i++){ await sleep(200); try { target = (await (await fetch('http://127.0.0.1:9333/json/list')).json()).find(t => t.type === 'page'); } catch {} }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let id = 0; const pending = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); if (pending.has(m.id)){ pending.get(m.id)(m); pending.delete(m.id); } };
const send = (method, params = {}) => new Promise(r => { pending.set(++id, r); ws.send(JSON.stringify({id, method, params})); });
await send('Page.enable'); await send('Runtime.enable');
await send('Page.navigate', {url});
await sleep(2500);
for (const st of steps){
  if (st.wait) await sleep(st.wait);    // real time, for CSS transitions
  if (st.js){
    const r = await send('Runtime.evaluate', {expression: st.js, returnByValue: true});
    if (r.result.exceptionDetails) console.log('ERR', st.js.slice(0, 60), JSON.stringify(r.result.exceptionDetails).slice(0, 400));
    else if (r.result.result && r.result.result.value !== undefined) console.log(st.js.slice(0, 50), '=>', JSON.stringify(r.result.result.value));
  }
  if (st.shot){
    const r = await send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(join(out, st.shot + '.png'), Buffer.from(r.result.data, 'base64'));
    console.log('shot', st.shot);
  }
}
ws.close(); chrome.kill();
