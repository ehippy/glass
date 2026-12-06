'use strict';
/*
  Mirror Swarm: one pool of GPU particles that morphs between scenes.

  URL params
    n=128|256|384|512   particle texture side (16k / 65k / 147k / 262k particles). default 256
    dpr=0.5..2          render scale. default 1
    bloom=0             disable the glow pass (cheaper)
    full=1              fill the whole window instead of a 9:16 portrait box
    kiosk=1             hide cursor and the on-screen hint
    debug=1             show fps
    auto=0              don't auto-cycle scenes
    glitch=0..3         quiver / pop / flicker intensity, 0 = off. default 1
    warp=0..3           how much the crisp words are dragged through the swarm's field. default 1
    ink=0               pin the crisp words back over the page as a canvas instead of drawing them
                        into the picture (they stop moving with the swarm; for comparing the two)
    reload=SECONDS      poll this file and reload when it changes (http only). default 2, 0 = off
    live=0              don't connect to glassd (demo / testing a scene without the assistant driving it)
    cc=1                closed captions on (off by default; she can turn them on)

  Keys: space / click = next scene, left arrow = previous, 1-9 0 = jump, a = toggle auto, g = glitch now
*/

// Startup, URL params and the WebGL2 context.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// A half-second hello, independent of the scene so live snapshots keep flowing.
const startup = document.getElementById('startup');
function showStartup(){
  startup.classList.remove('run');
  void startup.offsetWidth;
  startup.classList.add('run');
}
showStartup();
let serverBoot = null, pageHelloSent = false, displaySocket=null, screenReportAt=0, pendingScreenProbe=null;

// ---------- config ----------
const Q = new URLSearchParams(location.search);
const TEX = ({128:128,256:256,384:384,512:512})[+Q.get('n')] || 256;
const N = TEX * TEX;
const DPR = Math.min(Math.max(+Q.get('dpr') || 1, 0.5), 2);
const BLOOM = Q.get('bloom') !== '0';
const FULL = Q.get('full') === '1';
const KIOSK = Q.get('kiosk') === '1';
const DEBUG = Q.get('debug') === '1';
let auto = Q.get('auto') !== '0';
const GLITCH = Q.get('glitch') === null ? 1 : Math.min(Math.max(+Q.get('glitch') || 0, 0), 3);
const WARP = Q.get('warp') === null ? 1 : Math.min(Math.max(+Q.get('warp') || 0, 0), 3);
const INK_GL = Q.get('ink') !== '0';
if (KIOSK) document.body.classList.add('kiosk');

const canvas = document.getElementById('c');
const hud = document.getElementById('hud');
function fail(msg){ const e = document.getElementById('err'); e.style.display = 'flex'; e.textContent = msg; throw new Error(msg); }

const gl = canvas.getContext('webgl2', {antialias:false, alpha:false, depth:false, stencil:false, powerPreference:'high-performance'});
if (!gl) fail('WebGL2 is not available in this browser.');
let simInternal;
if (gl.getExtension('EXT_color_buffer_float')) simInternal = gl.RGBA32F;
else if (gl.getExtension('EXT_color_buffer_half_float')) simInternal = gl.RGBA16F;
else fail('Float render targets are not supported (need EXT_color_buffer_float).');
