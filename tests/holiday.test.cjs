'use strict';
// The holiday looks that move (page/holiday.js, page/holiday-looks.js), run without a GPU: a canvas
// whose every pixel is lit stands in for the shapes they sample.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const read = f => fs.readFileSync(path.join(__dirname, '..', 'page', f), 'utf8');

function page(now){
  const g2d = new Proxy({}, {get: (o, k) => k === 'getImageData' ? (x, y, w, h) => ({data: new Uint8Array(w * h * 4).fill(255)})
    : k === 'measureText' ? s => ({width: s.length * 80}) : k in o ? o[k] : () => {}, set: (o, k, v) => { o[k] = v; return true; }});
  const clock = {now}, RealDate = Date;
  class FakeDate extends RealDate { constructor(...a){ super(...(a.length ? a : [clock.now])); } static now(){ return clock.now; } }
  const ctx = vm.createContext({console, window: {}, Date: FakeDate, document: {createElement: () => ({getContext: () => g2d})}, clock});
  vm.runInContext(`const rnd = Math.random, TEX = 256, HOLI_N = TEX * 12, HOLI_START = TEX * 4, aspect = 0.5625, targetTex = null;
    const buf = new Float32Array((HOLI_START + HOLI_N + 8) * 4), PALETTE_FLAT = new Float32Array(48), live = {state: 'ambient'};
    const gl = new Proxy({}, {get: () => () => {}}), away = (a, b) => { for (let i = a; i < b; i++) buf[i*4+3] = 4; };
    let cur = 'ambient', lift = 0, music = null, rebuilt = 0;
    const nowPlaying = () => music, uploadScene = () => { rebuilt++; };`, ctx);
  vm.runInContext(read('holiday.js') + '\n' + read('holiday-looks.js').replace("'use strict';", ''), ctx);
  const run = code => vm.runInContext(code, ctx);
  return {run, clock, go(seconds){ for (let k = 0; k < seconds * 30; k++){ clock.now += 1000 / 30; run('holidayStep(1 / 30)'); } }};
}
const LOOKS = ['newyear', 'valentines', 'piday', 'maythe4th', 'july4', 'halloween', 'thanksgiving', 'birthday'];

test('every look glassd names is drawn by the page', () => {
  const rust = fs.readFileSync(path.join(__dirname, '..', 'glassd', 'src', 'holiday.rs'), 'utf8');
  const named = [...rust.match(/LOOKS: &\[[^=]*= &\[([\s\S]*?)\];/)[1].matchAll(/\("(\w+)",/g)].map(m => m[1]);
  const p = page(+new Date(2027, 5, 1, 12));
  assert.deepEqual(named.sort(), [...p.run('[...Object.keys(HOLIDAY_LOOKS), ...Object.keys(HOLIDAY_MOVING)]')].sort());
});

test('a moving look stays in its own particles, finite and in its own colors', () => {
  for (const look of LOOKS){
    const p = page(+new Date(2027, 5, 1, 12));
    p.run(`holidaySet('${look}', 'Ada')`);
    p.go(90);
    assert.ok(p.run('holiNext') > 50, look + ' draws something');
    assert.equal(p.run('buf.every(Number.isFinite)'), true, look);
    assert.equal(p.run('buf.subarray(0, HOLI_START * 4).every(x => x === 0) && buf.subarray((HOLI_START + HOLI_N) * 4).every(x => x === 0)'), true, look);
    const codes = new Set(p.run('Array.from({length: holiNext}, (_, k) => buf[(HOLI_START + k) * 4 + 3])'));
    for (const c of codes) assert.ok(c % 16 === 1 && c >= 16 * 8 + 1 && c <= 16 * 15 + 1, `${look}: ${c}`);
  }
});

test('the last minute of the year takes the clock\'s place, and gives it back', () => {
  const p = page(+new Date(2026, 11, 31, 23, 58, 50));
  p.run(`holidaySet('newyear')`);
  p.go(5); assert.equal(p.run('holiCenter'), false);
  p.go(15); assert.equal(p.run('holiCenter'), true);
  p.run(`cur = 'now_playing'; music = {title: 'a song'}`);      // never over the music
  p.go(1); assert.equal(p.run('holiCenter'), false);
  p.run(`cur = 'ambient'; music = null`);
  p.go(60); assert.equal(p.run('holiCenter'), true);            // the new year, after midnight
  p.go(125); assert.equal(p.run('holiCenter'), false);
});

test('a widget in the middle steps aside and comes back; a conversation or a video keeps it', () => {
  const p = page(+new Date(2027, 5, 1, 12));
  const widgets = read('widgets.js').match(/function activeWidgets\(\)\{[\s\S]*?\n\}/)[0];
  p.run(`cur = 'center_widget'; var stage = {}, widgetRotations = [], widgetInputs = () => ({}), GlassWidgets = {candidates: () => []},
    widgetScheduler = {select: () => [{slot: 'center'}, {slot: 'shelf'}]}; ${widgets}`);
  p.run(`holidaySet('birthday', 'Ada')`);
  p.go(1); assert.equal(p.run('activeWidgets().map(w => w.slot).join()'), 'shelf');
  p.run(`live.state = 'listen'`); p.go(1); assert.equal(p.run('activeWidgets().map(w => w.slot).join()'), 'center,shelf');
  p.run(`live.state = 'ambient'`); p.go(1); assert.equal(p.run('holiCenter'), true);
  p.run(`var glassVideo = window.glassVideo = {active: () => true}`); p.go(1); assert.equal(p.run('holiCenter'), false);
  p.run(`window.glassVideo = null`); p.go(30); assert.equal(p.run('activeWidgets().map(w => w.slot).join()'), 'center,shelf');
});

test('a birthday greets whoever wakes the glass, and the same message again changes nothing', () => {
  const p = page(+new Date(2027, 5, 1, 12));
  p.run(`holidaySet('birthday', 'Ada')`);
  p.go(40); assert.equal(p.run('holiCenter'), false);
  p.run(`holidaySet('birthday', 'Ada')`);
  p.go(1); assert.equal(p.run('holiCenter'), false);
  p.run(`cur = 'off'`); p.go(1); p.run(`cur = 'ambient'`);
  p.go(1); assert.equal(p.run('holiCenter'), true);
  p.run('holidaySet(null)');
  assert.equal(p.run('holiCenter'), false);
  assert.equal(p.run('holiMove'), null);
});
