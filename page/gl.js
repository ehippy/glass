'use strict';
// Shaders, programs, textures and framebuffers, the crisp ink, resizing.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// ---------- shaders ----------
const VS_FULL = `#version 300 es
out vec2 vUv;
void main(){
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  vUv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

// The field everything drifts in. Both the simulation and the crisp ink (see FS_INK) use this one,
// so a word's particles and the readable word over them wander together.
const FLOW = `
vec3 flow(vec3 p, float t){
  vec3 q = p * 2.1;
  vec3 a = vec3(sin(q.y*1.7 + t*0.7) + sin(q.z*2.3 - t*0.5),
                sin(q.z*1.9 + t*0.6) + sin(q.x*2.1 + t*0.4),
                sin(q.x*1.6 - t*0.8) + sin(q.y*2.7 + t*0.3));
  vec3 r = q * 2.3 + a * 0.9;
  vec3 b = vec3(sin(r.y*1.3 - t*0.9), sin(r.z*1.1 + t*0.8), sin(r.x*1.2 - t*0.7));
  return a * 0.6 + b * 0.6;
}`;

// Simulation step: spring toward the scene target + curl-ish flow field.
const FS_UPDATE = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D uPos, uVel, uTarget;
uniform int uTexW;
uniform vec4 uGhost; // listen, think, voice, assembly
uniform mat4 uBones[36];
uniform vec4 uMouth;
uniform vec4 uExpression; // eye target, brow height, cheek lift, chest turn
uniform float uInhale;
uniform vec4 uHead;  // yaw, pitch, roll, blink
uniform float uDt, uTime, uTrans, uSpring, uDamp, uTurb, uBurst, uJit, uAngle, uPulse, uStarStart;
uniform vec4 uKick;   // glitch pop: center xy, radius, strength (strength 0 = none)
uniform float uBreath;        // 0..1 slow shared swell
uniform float uSnap, uBlast;  // snap transition: collapse to a point while uSnap > 0, then a one-frame outward blast
uniform float uBassPush, uRipple, uOnset;   // live sound: orb swell, outward rings, one-frame shove on attacks
// live sound, sample-accurate: 256x4 texture, rows = mic wave, mic spectrum, voice wave, voice spectrum
uniform sampler2D uAudio;
uniform float uAudioRow, uScope;            // row of the active source's wave (0 mic, 2 voice); loudness x orb-ness
uniform float uTimerFrac;                   // timer scene: fraction of the ring still left
uniform float uFxStart, uFxEnd;             // effects pool (flag 6): JS places and aims these directly
uniform vec2 uFxSpring, uFxDamp;            // ...per channel (the timer's bell needs a stiff one)
uniform float uAspect;
uniform float uSecond;                      // the second hand's angle (flag 14)
uniform float uWobble;                      // her laugh: the voice ring bounces
uniform float uCollapse;                    // talked over: her ring falls in on itself
uniform float uLift;                        // her orb and rings, raised clear of the shelf when it's in use
uniform float uThinkPhase, uThinkOpen;      // where the thinking spot is; the ring opens as words arrive
uniform float uDriftTurb;                   // the weather field's wander (flag 15)
uniform float uStream;                      // how far the video's wisps have streamed (flag 8), loud = faster
uniform float uStreamLevel;                 // and how loud it is now (0..1): louder swirls wider and further
uniform vec2 uHoliRange;                    // the holiday look's slice (holiday.js): its own steady spring
layout(location=0) out vec4 oPos;
layout(location=1) out vec4 oVel;

${FLOW}
vec2 turnGhost(vec2 p, float a){ float c = cos(a), s = sin(a); return mat2(c,s,-s,c)*p; }
vec3 rotY(vec3 p, float a){ float c = cos(a), s = sin(a); return vec3(c*p.x + s*p.z, p.y, -s*p.x + c*p.z); }

void main(){
  ivec2 c = ivec2(gl_FragCoord.xy);
  vec3 p = texelFetch(uPos, c, 0).xyz;
  vec3 v = texelFetch(uVel, c, 0).xyz;
  vec4 t = texelFetch(uTarget, c, 0);
  float id = float(c.y * uTexW + c.x);

  // each particle re-converges at a slightly different moment after a scene change
  float delay = fract(sin(id * 12.9898) * 43758.5453) * 0.8;
  float settle = smoothstep(delay, delay + 0.6, uTrans);

  // target w = flag + 16 * palette index (see tint()); the index rides along in the position's w
  float code = floor(t.w + 0.5);
  int f = int(mod(code, 16.0));
  float colorIdx = floor(code / 16.0);
  bool star = id >= uStarStart;
  bool dock = f >= 10 && f <= 13;
  // Dock particles use the very same animation flags, in a translated local space.
  if (dock) f = f == 10 ? 2 : f == 13 ? 1 : f == 11 ? 3 : 5;
  bool holi = id >= uHoliRange.x && id < uHoliRange.y;
  // flag 9: a holiday snowflake's particle. Target xy is its place in the flake (unturned), z the
  // flake's seed: the flake falls, sways and turns, worked out from the time so it wraps cleanly,
  // jumping back to the top unseen when its fall comes round again.
  if (f == 9){
    float s = floor(t.z);
    float h1 = fract(sin(s * 12.9898) * 43758.5453), h2 = fract(sin(s * 78.233) * 43758.5453), h3 = fract(sin(s * 39.425) * 43758.5453);
    float ph = fract(h1 + uTime / (34.0 + 26.0 * h2));
    float A = uAspect;
    vec2 at = vec2((h3 * 2.0 - 1.0) * A * 0.88 + 0.05 * sin(uTime * (0.21 + 0.2 * h1) + h2 * 6.2831853), 1.12 - ph * 2.3);
    float a = uTime * (0.12 + 0.18 * h2) * (h1 > 0.5 ? 1.0 : -1.0) + h3 * 6.2831853;
    float ca = cos(a), sa = sin(a), sc = 0.75 + 0.55 * h3;
    // tipped a little in depth as it turns, so it catches the light like a real flake
    vec3 q = vec3(at + vec2(ca * t.x - sa * t.y, sa * t.x + ca * t.y) * sc * vec2(1.0, 0.85 + 0.15 * cos(uTime * 0.5 + h1 * 9.0)), -0.05 + (h2 - 0.5) * 0.1);
    float prev = texelFetch(uVel, c, 0).w;
    if (ph < prev - 0.5){ p = q; v = vec3(0.0); }
    else { v += ((q - p) * 60.0 - v * 2.0 * sqrt(60.0)) * uDt; p += v * uDt; }
    oPos = vec4(p, colorIdx);
    oVel = vec4(v, max(ph, 1e-3));
    return;
  }
  // flag 1, in a holiday look: one that moves by itself (holiday-looks.js) and says each frame where
  // the particle is (xy) and how bright (z), which rides to VS_POINTS in vel.w, over 2
  if (holi && f == 1){
    oPos = vec4(t.xy, 0.0, colorIdx);
    oVel = vec4(0.0, 0.0, 0.0, 2.0 + t.z);
    return;
  }
  // the rest of a holiday look holds its place on a steady spring of its own, gently alive, and
  // ignores the scene's transitions, snaps and blasts
  if (holi){
    vec3 tg = t.xyz;
    if (f == 4){
      vec2 d = p.xy + (vec2(fract(sin(id * 3.7) * 43758.5), fract(sin(id * 5.3) * 43758.5)) - 0.5) * 0.02;
      tg = vec3(normalize(d) * (2.4 + fract(sin(id * 9.1) * 43758.5)), p.z);
    }
    tg += flow(tg * 1.3 + vec3(id * 0.0007), uTime * 0.4) * 0.0012;
    v = (v + ((tg - p) * 14.0 + flow(p, uTime) * 0.002) * uDt) * exp(-5.0 * uDt);
    p += v * uDt;
    oPos = vec4(p, colorIdx);
    oVel = vec4(v, 0.0);
    return;
  }
  // flag 8: a wisp streaming off a video's edge, worked out from uStream so it wraps cleanly.
  // Target xy is where it leaves the edge, z which way it goes (0 up, 1 down, 2 left, 3 right).
  // It flows out, curling sideways more the further it gets, fades (VS_POINTS, from vel.w, how far
  // along it is), and starts again at the edge: jumping there, unseen, when its run wraps.
  if (f == 8){
    float h1 = fract(sin(id * 12.9898) * 43758.5453), h2 = fract(sin(id * 78.233) * 43758.5453), h3 = fract(sin(id * 39.425) * 43758.5453);
    int dir = int(t.z + 0.5);
    vec2 outw = dir == 0 ? vec2(0.0, 1.0) : dir == 1 ? vec2(0.0, -1.0) : dir == 2 ? vec2(-1.0, 0.0) : vec2(1.0, 0.0);
    float ph = fract(h1 + uStream * (0.6 + 0.8 * h2));
    float L = uStreamLevel;
    vec3 q = vec3(t.xy + outw * (0.004 + ph * (0.07 + 0.2 * h3) * (0.8 + 0.9 * L)), (h3 - 0.5) * 0.02);
    // a swirl: each strand corkscrews out, its loops wider the further it gets and the louder it is
    vec2 across = vec2(-outw.y, outw.x);
    float turn = ph * (5.0 + 5.0 * h2) + h1 * 6.2831853 + uTime * (0.8 + 1.2 * L) * (h2 > 0.5 ? 1.0 : -1.0);
    float loop = ph * (0.012 + 0.05 * L + 0.02 * h3);
    q.xy += across * sin(turn) * loop + outw * cos(turn) * loop * 0.5;
    q.z += cos(turn) * loop;
    q.xy += across * flow(vec3(q.xy * 3.0, h1 * 7.0), uTime * 0.5).x * 0.04 * ph;
    float prev = texelFetch(uVel, c, 0).w;
    if (ph < prev - 0.5){ p = q; v = vec3(0.0); }   // wrapped: back to the edge
    else {                                          // otherwise follow its place, closely
      float K = mix(6.0, 140.0, settle);
      v += ((q - p) * K - v * 2.0 * sqrt(K)) * uDt;
      p += v * uDt;
    }
    oPos = vec4(p, colorIdx);
    oVel = vec4(v, max(ph, 1e-3));
    return;
  }
  // flag 15: a drifting field; target xy is a velocity, not a place.
  if (f == 15){
    vec2 drift = t.xy;
    if (t.z > 0.5){
      // weather behind the resting clock, worked out from the time alone so it wraps cleanly:
      // runs of z particles fall together as one streak (rain), single ones drift (snow, fog)
      float run = floor(t.z), gid = floor(id / run), k = mod(id, run);
      float h1 = fract(sin(gid * 12.9898) * 43758.5453), h2 = fract(sin(gid * 78.233) * 43758.5453), h3 = fract(sin(gid * 39.425) * 43758.5453);
      float A = uAspect + 0.1, span = 2.3;
      float x = mod((h1 * 2.0 - 1.0) * A + drift.x * uTime * (0.8 + 0.4 * h3) + A, 2.0 * A) - A;
      // falling, or hanging: in a few horizontal layers (z with a .5: fog, cloud) or anywhere (motes)
      float layer = (floor(h2 * 3.0) + 0.5) / 3.0 * 1.7 - 0.85 + 0.05 * sin(uTime * 0.07 + h1 * 3.0);
      float y = drift.y < -0.03
        ? 1.15 - fract(h2 + uTime * -drift.y * (0.85 + 0.3 * h3) / span) * span + k * 0.016
        : fract(t.z) > 0.25 ? layer + (h3 - 0.5) * 0.22 * (0.5 + h1) : (h2 * 2.0 - 1.0) * 1.05;
      vec3 q = vec3(x, y, (h3 - 0.5) * 0.4);
      q += flow(q * 1.5 + vec3(h3 * 9.0), uTime * 0.3) * uDriftTurb * 2.0;   // snow and fog wander
      oPos = vec4(q, colorIdx);
      oVel = vec4(drift, 0.0, 0.0);
      return;
    }
    // z = 0: drifts off and away (a swept-away note, a shrug)
    vec3 want = vec3(drift, 0.0) + flow(p * 1.7 + vec3(id * 0.001), uTime * 0.6) * 0.12;
    v = mix(v, want, 1.0 - exp(-3.0 * uDt));
    p += v * uDt;
    oPos = vec4(p, colorIdx);
    oVel = vec4(v, 0.0);
    return;
  }
  bool fx = f == 6;
  float fxCh = id < (uFxStart + uFxEnd) * 0.5 ? 0.0 : 1.0;
  vec3 tg = t.xyz;
  if (dock) tg.y += 0.78;
  if (f == 2) tg *= 1.0 + uPulse;                  // flag 2: orb pulses with the voice
  if (f == 1){                                     // flag 1: shells swell with bass, rings travel out with the mids
    float r = length(tg);
    // and each latitude follows its own slice of the spectrum: low end at the equator, highs at the poles
    float lat = abs(tg.y) / max(r, 1e-4);
    float band = texture(uAudio, vec2(0.02 + lat * 0.96, (uAudioRow + 1.5) / 4.0)).r;
    tg *= 1.0 + uBassPush * 0.10 + uRipple * 0.07 * sin(r * 40.0 - uTime * 16.0) + band * uScope * 0.16;
  }
  if (f == 5){                                     // flag 5: the voice ring
    // 0 at the bottom, 1 at the top, mirrored left/right so it closes without a seam
    float u = abs(atan(tg.x, -tg.y)) / 3.1415927;
    // broad shape from the spectrum (bass bulges the bottom, treble the top), fine detail from the waveform
    float band = texture(uAudio, vec2(0.02 + u * 0.96, (uAudioRow + 1.5) / 4.0)).r;
    float w = texture(uAudio, vec2(u, (uAudioRow + 0.5) / 4.0)).r * 255.0 / 127.0 - 128.0 / 127.0;
    tg.xy *= 1.0 + uPulse * 0.4 + (band * 0.30 + w * 0.16) * uScope;
    tg.xy *= 1.0 + uWobble * 0.09 * sin(uTime * 17.0 + u * 9.0);   // a laugh: the ring bounces
    tg.y += uWobble * 0.07 * abs(sin(uTime * 12.0));
  }
  if (f == 5 || f == 3) tg.xy *= 1.0 - 0.75 * uCollapse;
  if (f == 1 || f == 2) tg = rotY(tg, dock ? uTime * 0.7 : uAngle);     // flag 1 and 2: spin
  if (f == 3){                                     // flag 3: thinking ring, particles bunch into a bright spot that chases around it
    float R = length(tg.xy), a = atan(tg.y, tg.x);
    a -= 0.8 * sin(a - uThinkPhase);              // slide each particle along the ring toward the moving spot
    tg.xy = vec2(cos(a), sin(a)) * R * (1.0 + uThinkOpen * 0.18);   // opens up as her first words arrive
  }
  if (f == 7){                                     // flag 7: timer ring; the used-up part (clockwise from the top) leaves
    float a = atan(tg.x, tg.y);
    if ((a < 0.0 ? a + 6.2831853 : a) / 6.2831853 > uTimerFrac) f = 4;
  }
  if (f == 14){                                    // flag 14: the second hand, a spark orbiting the resting clock
    // a round spark: denser at its heart, fading out at the edge
    float sr = fract(sin(id * 3.1) * 43758.5), sa = fract(sin(id * 5.7) * 43758.5) * 6.2831853;
    vec2 off = vec2(cos(sa), sin(sa)) * sr * sr * 0.013;
    // an ellipse: wide enough to clear the date, short enough to stay above the shelf
    tg = vec3(t.xy + t.z * vec2(sin(uSecond), 0.75 * cos(uSecond)) + off, 0.0);
  }
  if (f == 4){                                     // flag 4: leave the screen, outward from wherever it is
    vec2 d = p.xy + (vec2(fract(sin(id * 3.7) * 43758.5), fract(sin(id * 5.3) * 43758.5)) - 0.5) * 0.02;
    tg = vec3(normalize(d) * (2.4 + fract(sin(id * 9.1) * 43758.5)), p.z);
  }
  // Ghost's target is a bind pose. Animate it before the spring step so
  // changing attention leaves momentum in the tips of the hair.
  float radiance = 1.0;
  bool portrait = colorIdx >= 32.0;
  if (portrait){
    float part = floor((colorIdx-32.0)/64.0);
    float listen = uGhost.x, think = uGhost.y, voice = uGhost.z;
    float seed = fract(id*0.618034);
    float t0 = uTime;
    float breath = uInhale;
    vec3 heart = vec3(0.0,-0.377,-0.264);
    if (part == 7.0){
      int joint = int(tg.y);
      tg = (uBones[joint]*vec4(tg.x,fract(tg.y),tg.z,1.0)).xyz;
      radiance = (joint%18 < 2 ? 0.86 : 1.36)+0.24*cos(tg.y*20.0+t0*2.5);
    } else if (part == 6.0){
      // Braided streams climb from the heart, curl over the crown and
      // shed sparks. Adjacent samples agree on the path at every time.
      float lane = tg.y, s = fract(tg.x+t0*(0.074+lane*0.003));
      float side = mod(lane,2.0)*2.0-1.0;
      float arc = sin(s*3.141593);
      float wave = s*7.0-t0*0.9+lane*0.18;
      float r = (0.33+0.052*sin(wave)+0.025*think)*arc;
      float dust = tg.z*(1.0+14.0*pow(seed,8.0));
      tg = vec3(side*(0.069+r+0.025*sin(wave*3.0)*arc)+dust,
                -0.377+1.257*s+0.052*sin(wave*2.0)*arc,
                -0.264+0.37*arc*cos(wave)+dust);
      float spark = pow(max(0.0,cos(9.0*s-2.6*t0+lane)),12.0);
      radiance = arc*smoothstep(0.0,0.15,s)*(0.39+spark*2.8+think*0.6+voice*(1.0-s));
    } else if (part == 4.0){
      vec2 d = tg.xy-heart.xy;
      float a = atan(d.y,d.x);
      float band = texture(uAudio,vec2(abs(a)/3.141593,(uAudioRow+1.5)*0.25)).r;
      float pulse = (0.5+0.28*band)*voice+0.18*listen;
      tg.xy += d*(pulse+0.09*sin(a*3.0+t0*2.0)+0.045*sin(7.0*a-3.0*t0));
      tg.z += 0.024*sin(2.0*a+t0);
      radiance = 0.74+0.9*voice+1.7*pow(max(0.0,cos(a-t0*2.2)),10.0);
    } else {
      float head = smoothstep(-0.24,0.06,tg.y);
      if (part == 0.0 || part == 5.0){
        float eye = 1.0-smoothstep(0.035,0.064,abs(abs(tg.x)-0.104));
        float lid = eye*(1.0-smoothstep(0.013,0.039,abs(tg.y-0.337)));
        tg.y += (0.337-tg.y)*uHead.w*lid;
        if (part == 5.0){
          tg.x += uExpression.x;
          tg.y += (0.005*think-0.003*listen)*(1.0-uHead.w);
          radiance = 1.42*(1.0-uHead.w);
        }
        float brow = eye*(1.0-smoothstep(0.0,0.045,abs(tg.y-0.394)));
        tg.y += brow*(0.027*uExpression.y+0.011*think*sign(tg.x));
        float cheek = 1.0-smoothstep(0.012,0.107,length(vec2(abs(tg.x)-0.13,tg.y-0.239)));
        tg.y += cheek*0.019*uExpression.z;
        tg.z -= cheek*0.015*uExpression.z;
        radiance *= 1.0+0.36*cheek*uExpression.z;
        float jaw = (1.0-smoothstep(0.098,0.119,tg.y))*(1.0-smoothstep(0.06,0.19,abs(tg.x)));
        float lips = 1.0-smoothstep(0.017,0.059,length(vec2(tg.x*0.54,tg.y-0.11)));
        tg.x *= 1.0+lips*(0.18*uMouth.z-0.31*uMouth.y);
        tg.y += lips*(0.11-tg.y)*uMouth.w*0.78;
        // Mandible hinges behind the lips, rotating the chin down and back.
        vec2 hinge = vec2(0.22,0.0);
        tg.yz = hinge+turnGhost(tg.yz-hinge,-0.22*uMouth.x*jaw);
        tg.z += 0.003*uMouth.x*jaw-0.023*lips*uMouth.y;
        float smile = (1.0-smoothstep(0.0,0.063,length(vec2(abs(tg.x)-0.078,tg.y-0.11))));
        tg.y += smile*(0.004+0.023*uExpression.z);
        tg.x += smile*sign(tg.x)*0.008*uExpression.z;
        // Grazing light moves across the cheek opposite the turn.
        radiance *= 1.0+1.3*smoothstep(0.034,0.105,tg.x*uHead.x);
      } else if (part == 2.0){
        float ribs = 1.0-smoothstep(0.10,0.46,abs(tg.y+0.55));
        tg.x *= 1.0+0.036*breath*ribs;
        tg.z -= ribs*(0.029*breath+0.026*listen);
        radiance *= 1.0+0.42*ribs*(0.5+0.5*breath);
      } else if (part == 1.0 || part == 3.0){
        float loose = smoothstep(0.0,1.0,0.48-tg.y);
        float wave = 6.0*tg.y+tg.z*7.0+t0*1.45;
        tg.x += loose*(0.104*sin(wave)+0.044*sin(wave*2.1+t0)+0.06*think*sign(tg.x));
        tg.z += loose*0.11*cos(wave);
        if (part == 3.0){
          tg += (0.22+0.34*think)*flow(vec3(id*0.014,tg.xy),t0*0.48);
          tg.y += 0.12*sin(t0+seed*6.28);
        }
        radiance = 0.83+1.6*pow(max(0.0,cos(tg.y*8.0-t0*2.3+tg.z*6.0)),8.0);
      }
      // Pivot about the base of the skull, blending down the neck.
      tg.y -= 0.13;
      tg = rotY(tg,uHead.x*head);
      tg.yz = turnGhost(tg.yz,uHead.y*head);
      tg.xy = turnGhost(tg.xy,uHead.z*head);
      tg.y += 0.13;
      tg.x += head*0.022*sin(0.91*t0);
      tg.z -= head*0.057*listen;
      float wave = length(tg-heart)*11.0-4.8*t0;
      radiance *= 1.0+1.9*voice*pow(max(0.0,cos(wave)),6.0);
    }
    float trunk = (part == 6.0 ? 0.0 : 1.0-smoothstep(-0.25,0.18,tg.y));
    tg = rotY(tg,uExpression.w*trunk);
    tg.y += (0.012+0.016*trunk)*breath;
    tg.x += 0.025*sin(t0*0.89)*trunk;
    // Pull the camera back to keep the hands and elbows in frame.
    tg = (tg+vec3(0.0,0.167,0.0))*0.855;
    // Stagger the release from a rotating shell. The face resolves first.
    if (uGhost.w < 1.0){
      float start = 0.32*seed+(part == 0.0 || part == 5.0 ? 0.0 : 0.18);
      float f0 = smoothstep(start,start+0.50,uGhost.w);
      float lane = floor(fract(id*0.13785)*5.0);
      float a = (lane+seed)*1.256637+t0*1.25+f0*4.7;
      float h = fract(id*0.414214)*2.0-1.0;
      float r = sqrt(max(0.0,1.0-h*h))*0.14;
      vec3 shell = vec3(r*cos(a),h*0.14,r*sin(a));
      float lift = sin(f0*3.141593);
      vec3 spiral = vec3(0.40*cos(a),0.12*h+0.8*(f0-0.5),0.31*sin(a));
      tg = mix(mix(shell,tg,f0),spiral,lift);
      radiance = mix(0.14,radiance,f0)*(1.0-0.85*lift);
    }
  }
  // text/line-art targets (flag 0, not a star) stay crisp: almost no shimmer or steady turbulence
  bool crisp = f == 0 && !star;
  if (!star && !fx) tg.xy *= 1.0 + uBreath * (crisp ? 0.006 : 0.03);
  bool scope = f == 5;
  tg += flow(tg * 1.3 + vec3(id * 0.0007), uTime * 0.6) * (fx ? 0.0008 : crisp ? 0.0012 : (scope || f == 3 || f == 7) ? 0.0015 : uJit);

  if (dock) tg.y -= 0.78;
  else if (f == 1 || f == 2 || f == 3 || f == 5) tg.y += uLift;
  // effects keep their own springs, independent of the scene and its transitions
  float spring = fx ? (fxCh < 0.5 ? uFxSpring.x : uFxSpring.y) : dock ? 18.0 : uSpring;
  float damp = fx ? (fxCh < 0.5 ? uFxDamp.x : uFxDamp.y) : dock ? 6.0 : uDamp;
  float k    = mix(spring * 0.04, spring, fx ? 1.0 : settle);
  float turb = fx ? 0.004 : mix(uBurst, uTurb * (crisp ? 0.10 : 1.0), settle);
  bool snap = uSnap > 0.0 && !star && !fx;
  if (dock) turb = (f == 3 || f == 5) ? 0.008 : 0.045;
  if (snap && !dock){                              // everything rushes into one tight bright knot
    tg = (vec3(fract(sin(id * 1.7) * 4375.5), fract(sin(id * 2.3) * 3758.3), fract(sin(id * 3.1) * 5453.1)) - 0.5) * 0.035;
    k = uSpring * 1.6; turb = 0.02;
  }
  vec3 acc = (tg - p) * k + flow(p, uTime) * turb;
  v = (v + acc * uDt) * exp(-damp * uDt);
  if (uOnset > 0.0 && !crisp && !star && !dock && !fx){
    float r = fract(sin(id * 6.71) * 43758.5453);
    v += normalize(p + vec3(1e-4, 2e-4, 0.0)) * uOnset * (0.3 + r);
  }
  if (uBlast > 0.0 && !star && !dock && !fx){
    float r = fract(sin(id * 4.13) * 43758.5453);
    v += normalize(p + vec3(1e-4, 2e-4, 0.0)) * uBlast * (0.4 + r);
  }
  // one-frame pop from a round patch, strongest at its center; the spring snaps it back.
  // A negative strength pulls inward instead (her ring collapsing when you talk over her).
  vec2 kd = p.xy - uKick.xy;
  float kr = length(kd);
  if (uKick.w != 0.0 && kr < uKick.z){
    float r = fract(sin(id * 78.233 + uTime) * 43758.5453);
    v.xy += (kd / max(kr, 1e-4)) * uKick.w * (1.0 - kr / uKick.z) * (0.5 + r);
  }
  p += v * uDt;
  // the scope ring tracks its target almost directly; a spring would low-pass the waveform away
  if (scope && settle > 0.95 && !snap){ p = mix(p, tg, 0.6); v *= 0.5; }
  // Track fast lid and mouth movements more closely than the hair.
  if (portrait && settle > 0.95 && (colorIdx < 96.0 || (colorIdx >= 352.0 && colorIdx < 416.0))){
    p = mix(p,tg,1.0-exp(-uDt*28.0));
    v *= 0.48;
  }
  oPos = vec4(p, colorIdx);
  oVel = vec4(v, portrait ? radiance : 0.0);
}`;

const VS_POINTS = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D uPos, uVel;
uniform int uTexW;
uniform float uAspect, uPx, uPxW, uStarStart;
uniform float uQuiv, uSeed, uFlick;   // glitch: per-particle fuzz, per-frame seed, brightness
uniform float uTime, uBreath;
uniform float uBright;                // per-scene overall brightness (ambient is dim, off fades to 0)
uniform vec2 uWidgetRange;             // widgets keep a readable brightness in ambient mode
uniform float uGlow, uGlintRate;      // live sound: loudness brightens, treble adds sparkles
uniform vec2 uShake;                  // glitch: whole-frame offset
uniform vec3 uPalette[16];            // particle colors; index 0 is plain white, 8-15 the holiday look's
uniform vec2 uFxRange, uFxAlpha;      // effects pool and each channel's fade
uniform float uWidgetFloor;           // widgets and effects stay readable even when the scene is dim
uniform float uBreathAmt;             // how much the slow breath swells brightness (more on the resting clock)
uniform sampler2D uVideo;             // the page's video, and where it is on screen (see videoRect)
uniform vec4 uVidRect;
uniform float uVidOn;
uniform float uSplat;                 // >0: the glow pass, drawn at this fraction of the screen's size
uniform int uStride;                  // the glow pass draws every uStride-th particle, uStride times as bright
uniform vec2 uHoliRange;              // the holiday look's slice, and how far it's faded in
uniform float uHoliOn;
uniform vec3 uHoliBulbs;              // its lights: first particle, end, particles per bulb (they twinkle)
out float vB;
out vec3 vC;
flat out float vK;
float hash(float n){ return fract(sin(n) * 43758.5453); }
void main(){
  int id = gl_VertexID * max(uStride, 1);
  ivec2 c = ivec2(id % uTexW, id / uTexW);
  vec4 P = texelFetch(uPos, c, 0);
  vec3 p = P.xyz;
  vC = uPalette[int(clamp(P.w, 0.0, 15.0) + 0.5)];
  if (P.w >= 32.0){
    float shade = mod(P.w-32.0,64.0)/20.0;
    vC = mix(vec3(0.46,0.38,1.0),vec3(0.78,0.94,1.0),min(shade,1.0))*shade * (256.0/float(uTexW));
  }
  // palette 7: a wisp off the video's edge, colored by the picture right above or below it
  if (uVidOn > 0.5 && int(clamp(P.w, 0.0, 15.0) + 0.5) == 7){
    vec2 q = clamp((p.xy - uVidRect.xy) / uVidRect.zw, -1.0, 1.0);
    // from the edge it left and a little way into the picture, its colors pushed: a dark edge
    // still gives a colored wisp
    vec2 raw = (p.xy - uVidRect.xy) / uVidRect.zw, in2 = q - raw;
    in2 = dot(in2, in2) > 1e-8 ? normalize(in2) : vec2(0.0);
    vec3 col = vec3(0.0);
    for (int k = 0; k < 3; k++){
      vec2 s = clamp(q + in2 * float(k) * 0.12, -1.0, 1.0);
      col += textureLod(uVideo, vec2(s.x * 0.5 + 0.5, 0.5 - s.y * 0.97 * 0.5), 0.0).rgb;
    }
    col /= 3.0;
    col = max(mix(vec3(dot(col, vec3(0.299, 0.587, 0.114))), col, 1.8), 0.0);
    col *= max(1.0, 0.4 / max(max(col.r, col.g), max(col.b, 1e-3)));
    vC = col * 2.4 + 0.04;
  }
  vec4 V = texelFetch(uVel, c, 0);
  if (P.w >= 32.0){
    if (P.w >= 416.0 && P.w < 480.0) vC = mix(vC,vec3(1.0,0.66,0.32),0.68);
    vC *= V.w;
  }
  vec3 v = V.xyz;
  float persp = 1.0 / (1.0 + p.z * 0.45);
  vec2 s = vec2(p.x * persp / uAspect, p.y * persp) + uShake;
  float qn = float(id) * 0.1031 + uSeed;
  s += (vec2(hash(qn), hash(qn + 17.0)) - 0.5) * uQuiv;
  gl_Position = vec4(s, 0.0, 1.0);
  float sp = min(length(v), 2.5);
  float star = float(id) >= uStarStart ? 1.0 : 0.0;
  float sound = 1.0;
  // a few particles at a time catch the light for ~1/7 s
  bool holi = float(id) >= uHoliRange.x && float(id) < uHoliRange.y;
  bool bulb = float(id) >= uHoliBulbs.x && float(id) < uHoliBulbs.y;
  float glint = sound * (1.0 - star) * (holi ? 0.0 : 1.0) * step(0.9996 - uGlintRate * sound * 0.0015, hash(float(id) * 0.37 + floor(uTime * 7.0) * 13.1));
  float held = holi && V.w >= 2.0 ? V.w - 2.0 : 1.0;   // a moving look's own brightness (flag 1): brighter is bigger too
  bool widget = float(id) >= uWidgetRange.x && float(id) < uWidgetRange.y;
  // a widget mark traces a stroke that was tuned thin - a checklist rule, a sparkline - and a dot wider
  // than the stroke smears it. Widgets keep a fixed, view-sized dot; only the scene's letters follow
  // the canvas.
  gl_PointSize = (widget ? uPxW : uPx) * persp * (1.0 + sp * 0.5) * (1.0 - 0.35 * star) * (1.0 + 1.4 * glint) * (bulb ? 2.0 : 1.0 + clamp(held - 1.0, 0.0, 4.0) * 0.4);
  float depth = 1.0 + clamp(-p.z * 1.6, -0.35, 0.25);   // far side of the globe dimmer, near side brighter
  float breath = 1.0 + (1.0 - star) * (uBreath - 0.5) * uBreathAmt;
  bool fx = float(id) >= uFxRange.x && float(id) < uFxRange.y;
  float fxA = float(id) < (uFxRange.x + uFxRange.y) * 0.5 ? uFxAlpha.x : uFxAlpha.y;
  // effects are few particles carrying a shape across the screen: brighter than the swarm around them
  float brightness = fx ? 1.6 * uWidgetFloor * fxA : widget ? max(uBright, uWidgetFloor) : uBright;
  if (holi) brightness = max(uBright, uWidgetFloor) * uHoliOn * held;
  // a light twinkles on its own clock, now and then sparkles, and every half minute a chase runs
  // along the string
  if (bulb){
    float b = floor((float(id) - uHoliBulbs.x) / uHoliBulbs.z), nb = (uHoliBulbs.y - uHoliBulbs.x) / uHoliBulbs.z;
    float tw = 0.62 + 0.38 * sin(uTime * (0.7 + 1.6 * hash(b * 1.7)) + hash(b + 3.1) * 6.2831853);
    tw += 1.1 * step(0.985, hash(b * 7.3 + floor(uTime * 2.0)));
    float run = mod(uTime, 30.0) / 2.5 * 1.3 - 0.15;
    tw += 1.4 * exp(-pow((b / max(nb - 1.0, 1.0) - run) * 9.0, 2.0));
    brightness *= tw * 3.5;
  }
  // The glow pass draws each point as a 2x2 bilinear splat into the quarter-size buffer, carrying
  // the light the full-size point puts on screen (its falloff integrates to pi d^2 / 24), scaled
  // to the smaller buffer: what shrinking a full-size copy used to give, without drawing one.
  vK = 0.0;
  if (uSplat > 0.0){
    vK = 3.14159 * gl_PointSize * gl_PointSize / 24.0 * uSplat * uSplat * float(max(uStride, 1));
    gl_PointSize = 2.0;
  }
  vB = (0.32 + sp * 0.22) * persp * depth * (1.0 - 0.55 * star) * uFlick * breath * brightness * (1.0 + 2.5 * glint) * (1.0 + (1.0 - star) * uGlow * sound);
  // a streaming wisp (flag 8 leaves vel.w its run, 0..1) fades in off the edge and out as it goes
  if (V.w > 0.0 && int(clamp(P.w, 0.0, 15.0) + 0.5) == 7) vB *= smoothstep(0.0, 0.1, V.w) * (1.0 - V.w) * (1.0 - V.w) * 1.6;
}`;

const FS_POINTS = `#version 300 es
precision mediump float;
in float vB;
in vec3 vC;
flat in float vK;
out vec4 o;
void main(){
  if (vK > 0.0){
    vec2 t = abs(gl_PointCoord - 0.5) * 2.0;
    o = vec4(vC * (vB * vK * (1.0 - t.x) * (1.0 - t.y)), 1.0);
    return;
  }
  float d = length(gl_PointCoord - 0.5) * 2.0;
  float a = clamp(1.0 - d, 0.0, 1.0);
  a *= a;
  o = vec4(vC * (vB * a), 1.0);
}`;

// The video glassd plays in the page (video-stage.js), inside its frame.
const FS_FEED = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 o;
uniform float uAspect, uFeed;
uniform vec4 uRect;
uniform sampler2D uVideo;
void main(){
  vec2 w = vec2((vUv.x * 2.0 - 1.0) * uAspect, vUv.y * 2.0 - 1.0);
  vec2 q = (w - uRect.xy) / uRect.zw;
  float m = step(abs(q.x), 1.0) * step(abs(q.y), 1.0);
  o = vec4(texture(uVideo, vec2(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5)).rgb * m * uFeed, 1.0);
}`;
let videoTex = null, vidAmt = 0;   // the page's video frame (FS_FEED, VS_POINTS) and how faded in it is
// The newest frame of the page's video into videoTex (only when there's a new one). False until
// there's a frame to draw.
function uploadVideo(){
  const gv = window.glassVideo;
  if (!gv || !gv.ready()) return false;
  let first = false;
  if (!videoTex){
    videoTex = gl.createTexture(); first = true;
    gl.bindTexture(gl.TEXTURE_2D, videoTex);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]])
      gl.texParameteri(gl.TEXTURE_2D, k, v);
  }
  gl.activeTexture(gl.TEXTURE5); gl.bindTexture(gl.TEXTURE_2D, videoTex);
  if (gv.fresh() || first) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, gv.el);
  return true;
}
// Where the video's picture is right now, as [cx, cy, half width, half height] in the swarm's
// units: the scene's frame, or its widget's place (worked out when the widget was drawn); null when
// it isn't on screen.
function videoRect(){
  const gv = window.glassVideo;
  if (!gv || !gv.ready()) return null;
  if (cur === 'video') return feedRect;
  for (const e of widgetState.slots.values()) if (e.id === 'local/video' && e.cache && e.cache.vrect) return e.cache.vrect;
  return null;
}

// The video's subtitles over its picture: along the bottom of vr ([cx, cy, half w, half h] in the
// swarm's units), fading with it. Writes only when the line or its place changes.
let vsubSeen = '';
function placeSubs(vr){
  const el = document.getElementById('vsub'), gv = window.glassVideo;
  const text = vr && gv && gv.caption ? gv.caption() : '';
  if (!el) return;
  if (!text){
    if (vsubSeen){ el.style.display = 'none'; vsubSeen = ''; }
    return;
  }
  const r = canvas.getBoundingClientRect();
  const left = r.left + (vr[0] - vr[2] + aspect) / (2 * aspect) * r.width, width = vr[2] / aspect * r.width;
  const bottom = r.top + (1 - (vr[1] - vr[3])) / 2 * r.height, height = vr[3] * r.height;
  const size = Math.max(12, Math.min(height * 0.075, width * 0.036));
  const sig = `${text}|${left | 0}|${width | 0}|${bottom | 0}|${size | 0}|${(vidAmt * 20) | 0}`;
  if (sig === vsubSeen) return;
  vsubSeen = sig;
  el.textContent = text;
  Object.assign(el.style, {display: 'block', left: left + 'px', width: width + 'px', top: (bottom - height * 0.06) + 'px',
                           fontSize: size + 'px', opacity: Math.min(1, vidAmt).toFixed(2)});
}

const FS_DOWN = `#version 300 es
precision mediump float;
in vec2 vUv; out vec4 o;
uniform sampler2D uTex; uniform vec2 uTexel;
void main(){
  vec3 s = texture(uTex, vUv + uTexel * vec2(-1.0,-1.0)).rgb
         + texture(uTex, vUv + uTexel * vec2( 1.0,-1.0)).rgb
         + texture(uTex, vUv + uTexel * vec2(-1.0, 1.0)).rgb
         + texture(uTex, vUv + uTexel * vec2( 1.0, 1.0)).rgb;
  o = vec4(s * 0.25, 1.0);
}`;

const FS_BLUR = `#version 300 es
precision mediump float;
in vec2 vUv; out vec4 o;
uniform sampler2D uTex; uniform vec2 uDir;
void main(){
  vec3 s = texture(uTex, vUv).rgb * 0.2270270270;
  s += texture(uTex, vUv + uDir * 1.3846153846).rgb * 0.3162162162;
  s += texture(uTex, vUv - uDir * 1.3846153846).rgb * 0.3162162162;
  s += texture(uTex, vUv + uDir * 3.2307692308).rgb * 0.0702702703;
  s += texture(uTex, vUv - uDir * 3.2307692308).rgb * 0.0702702703;
  o = vec4(s, 1.0);
}`;

const FS_COMP = `#version 300 es
precision mediump float;
in vec2 vUv; out vec4 o;
uniform sampler2D uScene, uBloom; uniform float uAmt;
void main(){
  o = vec4(texture(uScene, vUv).rgb + texture(uBloom, vUv).rgb * uAmt, 1.0);
}`;
// The glow laid over the picture already on screen (blended ONE, ONE).
const FS_GLOW = `#version 300 es
precision mediump float;
in vec2 vUv; out vec4 o;
uniform sampler2D uBloom; uniform float uAmt;
void main(){ o = vec4(texture(uBloom, vUv).rgb * uAmt, 1.0); }`;

// The crisp words: painted once in 2D, then warped by the same field the particles spring through,
// so the readable word and the swarm it is spelled out of move as one thing. The field is smooth
// and slow, so the displacement is worked out once per corner of a mesh rather than once per
// pixel, and the words themselves still sample at full resolution. The 2D canvas hands the ink over
// in premultiplied alpha; its uv runs right and down where the swarm's y runs up.
const VS_INK = `#version 300 es
precision highp float;
layout(location=0) in vec2 aPos;     // this corner's place on the canvas, -1..1
uniform float uAspect, uTime, uBreath, uTurb, uWarp, uKickK, uWander;
uniform vec2 uShake;                 // the whole-frame shiver, in the space particles are clipped through
uniform vec4 uKick;                  // the same round pop: center xy, radius, strength
out vec2 vUv;
${FLOW}
void main(){
  vec2 w0 = vec2(aPos.x * uAspect, aPos.y);                    // the swarm's own coordinates, y up
  vec2 w = w0 * (1.0 + uBreath * 0.006);                       // the breath a text target takes
  vec3 pos = vec3(w, 0.0);
  // a text target's own shimmer, then its tenth of the turbulence, then the burst drift while the
  // scene is still converging and its springs are slack (see inkStep)
  vec2 d = (flow(pos * 1.3, uTime * 0.6) * 0.0012 + flow(pos, uTime) * (uTurb * 0.10 + uWander)).xy * uWarp;
  // the pop: shoved outward from its center, easing back with the springs (uKickK decays there)
  vec2 kd = pos.xy - uKick.xy;
  float kr = length(kd);
  d += (kd / max(kr, 1e-4)) * uKick.w * max(0.0, 1.0 - kr / max(uKick.z, 1e-4)) * uKickK;
  vec2 p = w / vec2(uAspect, 1.0) + d / vec2(uAspect, 1.0) + uShake;
  // the ink is always read from a word's own place; the corner is drawn where the swarm's copy of
  // it has been pushed to, which is what makes the two move as one (and stretches the letters
  // along with everything else)
  vUv = vec2(aPos.x * 0.5 + 0.5, 0.5 - aPos.y * 0.5);
  gl_Position = vec4(p, 0.0, 1.0);
}`;

const FS_INK = `#version 300 es
precision mediump float;
in vec2 vUv; out vec4 o;
uniform sampler2D uInk;
uniform vec3 uQuiv;          // quiver: xy which way, z how far apart the ghost copies sit
uniform float uInkA, uGain;  // how much ink is on screen, and how bright it is
void main(){
  vec4 ink = textureLod(uInk, vUv, 0.0);
  // a quiver fuzzes the particles clean off register: the word reads as two faint copies. Color and
  // opacity are scaled together, so dimming the ink never leaves dark letter-shaped holes punched
  // in whatever is behind it.
  vec4 g = max(ink, textureLod(uInk, vUv + uQuiv.xy * uQuiv.z, 0.0));
  o = vec4(g.rgb * uGain, ink.a * min(1.0, uGain)) * uInkA;
}`;

function compile(type, src){
  const s = gl.createShader(type);
  gl.shaderSource(s, src); gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) fail('Shader error: ' + gl.getShaderInfoLog(s));
  return s;
}
function program(vs, fs){
  const p = gl.createProgram();
  gl.attachShader(p, compile(gl.VERTEX_SHADER, vs));
  gl.attachShader(p, compile(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) fail('Link error: ' + gl.getProgramInfoLog(p));
  p.loc = {};
  return p;
}
const L = (p, n) => (n in p.loc) ? p.loc[n] : (p.loc[n] = gl.getUniformLocation(p, n));
const f1 = (p, n, v) => gl.uniform1f(L(p, n), v);
const i1 = (p, n, v) => gl.uniform1i(L(p, n), v);
const f2 = (p, n, a, b) => gl.uniform2f(L(p, n), a, b);
const f3 = (p, n, a, b, c) => gl.uniform3f(L(p, n), a, b, c);
const f4 = (p, n, a, b, c, d) => gl.uniform4f(L(p, n), a, b, c, d);
function bindTex(unit, t, p, name){ gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t); i1(p, name, unit); }

const pUpd   = program(VS_FULL,   FS_UPDATE);
const pPts   = program(VS_POINTS, FS_POINTS);
const pFeed  = program(VS_FULL,   FS_FEED);
const pDown  = program(VS_FULL,   FS_DOWN);
const pBlur  = program(VS_FULL,   FS_BLUR);
const pComp  = program(VS_FULL,   FS_COMP);
const pGlow  = program(VS_FULL,   FS_GLOW);
const pInk   = program(VS_INK,    FS_INK);

// ---------- textures / framebuffers ----------
function makeTex(w, h, internal, format, type, filter, data){
  const t = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texImage2D(gl.TEXTURE_2D, 0, internal, w, h, 0, format, type, data || null);
  return t;
}
function makeFbo(texs){
  const f = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, f);
  texs.forEach((t, i) => gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + i, gl.TEXTURE_2D, t, 0));
  gl.drawBuffers(texs.map((_, i) => gl.COLOR_ATTACHMENT0 + i));
  if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) fail('Framebuffer incomplete.');
  return f;
}

const initPos = new Float32Array(N * 4);
for (let i = 0; i < N; i++){
  initPos[i*4]   = (Math.random()*2 - 1) * 0.9;
  initPos[i*4+1] = (Math.random()*2 - 1) * 0.9;
  initPos[i*4+2] = (Math.random() - 0.5) * 0.6;
  initPos[i*4+3] = 0;   // palette index: white
}
const initVel = new Float32Array(N * 4);
const sim = [0, 1].map(() => {
  const pos = makeTex(TEX, TEX, simInternal, gl.RGBA, gl.FLOAT, gl.NEAREST, initPos);
  const vel = makeTex(TEX, TEX, simInternal, gl.RGBA, gl.FLOAT, gl.NEAREST, initVel);
  return {pos, vel, fbo: makeFbo([pos, vel])};
});
let ping = 0;
const targetTex = makeTex(TEX, TEX, gl.RGBA32F, gl.RGBA, gl.FLOAT, gl.NEAREST, null);
const AUDIO_W = 256;
const audioBytes = new Uint8Array(AUDIO_W * 4).fill(128);
const audioTex = makeTex(AUDIO_W, 4, gl.R8, gl.RED, gl.UNSIGNED_BYTE, gl.LINEAR, audioBytes);

// screen-sized targets, rebuilt on resize
let W = 2, H = 2, aspect = 9 / 16;
let sceneTex = null, sceneFbo = null, bw = 2, bh = 2;
let blurA = null, blurB = null;
function freeTargets(){
  for (const o of [sceneTex && {t: sceneTex, f: sceneFbo}, blurA, blurB]){
    if (o){ gl.deleteTexture(o.t); gl.deleteFramebuffer(o.f); }
  }
  sceneTex = sceneFbo = null;
}
// The full-size copy the old glow was shrunk from: only made when a profile asks for that glow
// to compare against (perf {glow: 'scene'}).
function sceneTarget(){
  if (!sceneFbo){ const s = makeTarget(W, H); sceneTex = s.t; sceneFbo = s.f; }
  return sceneFbo;
}
function makeTarget(w, h){
  const t = makeTex(w, h, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR, null);
  return {t, f: makeFbo([t])};
}
// ---------- the crisp ink ----------
// The words the swarm spells out are painted once on a 2D canvas (see drawWidgetText) and handed
// up as this texture, so they are drawn inside the picture by the ink pass in the frame loop,
// warped by the same field as the particles, instead of pinned over the page where they sat dead
// still while the words they spell flew apart. Only their settling and their brightness are worked
// out in JS, in inkStep and inkBright.
let inkTex = null, inkW = 0, inkH = 0;
// Four cells across a tenth of the screen: finer than the field wants and finer than a pop's patch,
// at a fortieth of the corners a pixel-wise warp would put through it.
const INK_COLS = 48, INK_ROWS = 84, INK_TRIS = INK_COLS * INK_ROWS * 6;
const inkVao = (() => {
  const v = [];
  const gx = i => i / INK_COLS * 2 - 1, gy = j => j / INK_ROWS * 2 - 1;
  for (let j = 0; j < INK_ROWS; j++) for (let i = 0; i < INK_COLS; i++)
    v.push(gx(i), gy(j), gx(i + 1), gy(j), gx(i), gy(j + 1),
           gx(i), gy(j + 1), gx(i + 1), gy(j), gx(i + 1), gy(j + 1));
  const va = gl.createVertexArray(), b = gl.createBuffer();
  gl.bindVertexArray(va);
  gl.bindBuffer(gl.ARRAY_BUFFER, b);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(v), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  gl.bindVertexArray(null);
  return va;
})();
function uploadInk(){
  const w = widgetText.width, h = widgetText.height;
  gl.activeTexture(gl.TEXTURE0);
  if (!inkTex || w !== inkW || h !== inkH){
    if (inkTex) gl.deleteTexture(inkTex);
    inkTex = makeTex(w, h, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR, null);
    inkW = w; inkH = h;
  }
  gl.bindTexture(gl.TEXTURE_2D, inkTex);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);   // blended with (ONE, ONE_MINUS_SRC_ALPHA)
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, widgetText);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
}
function resize(){
  let w = innerWidth, h = innerHeight;
  if (!FULL){ h = Math.min(innerHeight, innerWidth * 16 / 9); w = h * 9 / 16; }
  canvas.style.width = w + 'px'; canvas.style.height = h + 'px';
  ccPlace();
  W = Math.max(4, Math.round(w * DPR)); H = Math.max(4, Math.round(h * DPR));
  canvas.width = W; canvas.height = H;
  aspect = W / H;
  freeTargets();
  if (BLOOM){
    bw = Math.max(2, W >> 2); bh = Math.max(2, H >> 2);
    blurA = makeTarget(bw, bh); blurB = makeTarget(bw, bh);
  }
  uploadScene(true);
  drawWidgetText(activeWidgets());   // the ink is sized to the canvas, so it is repainted with it
}
