'use strict';

// Sample the lit surface once. Area weighting keeps small triangles around
// the eyes and lips from turning into bright knots of particles.
function ghostSurface(){
  const faces = [];
  let area = 0;
  for (let i = 0; i < faceTriangles.length; i += 3){
    const [a,b,c] = faceTriangles.slice(i,i+3).map(j => faceXYZ.slice(j*3,j*3+3));
    const u = b.map((x,k) => x-a[k]), v = c.map((x,k) => x-a[k]);
    const nx = u[1]*v[2]-u[2]*v[1], ny = u[2]*v[0]-u[0]*v[2], nz = u[0]*v[1]-u[1]*v[0];
    const size = Math.hypot(nx,ny,nz);
    if (nz <= 0) continue;
    area += size;
    const light = Math.max(0, (-0.54*nx+0.58*ny+0.61*nz)/size);
    faces.push({a,u,v,area,light:0.31+1.18*light*light});
  }
  return function sample(){
    const pick = rnd()*area;
    let lo = 0, hi = faces.length-1;
    while (lo < hi){
      const m = (lo+hi)>>1;
      if (faces[m].area < pick) lo = m+1;
      else hi = m;
    }
    const {a,u,v,light} = faces[lo];
    const r = Math.sqrt(rnd()), s = rnd()*r;
    return [...a.map((x,k) => x+u[k]*(r-s)+v[k]*s),light];
  };
}

let ghostExit = null, ghostPrevious = null;
function ghostPortrait(){
  ghostExit = ghostPrevious = null;
  const sample = ghostSurface();
  for (let i = 0; i < SCENE_END; i++){
    const p = rnd()*1.55, side = rnd()<0.5 ? -1 : 1;
    let x,y,z,light,part = 0;
    if (p >= 1.21){
      // Cylinder coordinates, local to each arm, palm and finger bone.
      const q = rnd();
      const bone = (side>0 ? 18 : 0)+(q<0.3 ? Math.floor(rnd()*2) : q<0.56 ? 2 : 3+Math.floor(15*rnd()));
      const angle = rnd()*2*Math.PI, u = rnd();
      const radius = bone%18===2 ? 0.69+0.34*Math.sin(2.5*u) : 1.04-0.24*u;
      buf[i*4] = Math.cos(angle)*radius;
      buf[i*4+1] = bone+u*0.9999;
      buf[i*4+2] = Math.sin(angle)*radius;
      const shade = (bone%18<2 ? 6 : 10)+Math.round(17*Math.max(0,-Math.sin(angle)));
      buf[i*4+3] = 16*(32+64*7+shade);
      continue;
    }
    if (p < 0.42){
      [x,y,z,light] = sample();
      // Hollow out the brows and the line between the lips.
      const d = Math.abs(x)-3.25;
      if (Math.abs(d)<2 && Math.abs(y-4.46+0.16*d*d)<0.22) light *= 0.06;
      if (Math.abs(d)<1.5 && Math.abs(y-2.65)<0.53) light *= 0.09;
      if (Math.abs(x)<2.45 && Math.abs(y+4.2)<0.24) light *= 0.05;
      if (Math.abs(x)<1.85 && Math.abs(y+4.64)<0.21) light += 0.86;
      if (Math.abs(x)<2.1 && Math.abs(y+3.86+0.16*Math.cos(3*x))<0.15) light += 0.78;
      x *= 1-0.12*Math.min(1,Math.max(0,-y/7));
    } else if (p < 0.447){
      // Tapered eyelids with a small catchlight above each iris.
      const d = rnd()*2-1;
      x = side*(3.15+1.49*d);
      y = 2.64+0.14*d+(rnd()<0.72 ? 0.49 : -0.35)*(1-d*d)+gauss()*0.045;
      z = 3.92-0.34*d-0.27*d*d;
      light = 0.81*(1-d*d);
      if (rnd()<0.28){
        const a = rnd()*Math.PI*2, r = 0.289+0.025*gauss();
        x = side*3.15+r*Math.cos(a); y = 2.65+0.96*r*Math.sin(a);
        z = 3.94; light = 0.32; part = 5;
      }
      if (rnd()<0.061){
        x = side*3.13-0.08+gauss()*0.065; y = 2.71+gauss()*0.05;
        z = 3.95; light = 1.18; part = 5;
      }
    } else if (p < 0.697){
      // Locks start at an off-centre part, arc over the temples and
      // separate into long, windblown filaments.
      part = 1;
      const strand = Math.floor(rnd()*42), phase = strand*2.4;
      const t = rnd(), fall = Math.max(0,t-0.29)/0.71;
      const a = Math.min(t/0.29,1)*Math.PI/2;
      const width = 8.65+1.35*Math.sin(phase);
      x = -1.8*Math.cos(a)+side*(width*Math.sin(a)+fall*(4+3*Math.cos(phase)+2*Math.sin(9*t+phase)));
      y = 2+Math.cos(a)*(8+1.2*Math.sin(phase))-fall*(26+9*Math.sin(phase));
      z = 2.8+3*Math.cos(phase)+fall*4*Math.sin(phase);
      light = (0.60+2.45*Math.pow(Math.abs(Math.sin(strand*7)),12))*(1-0.66*fall);
      if (rnd()<0.19) part = 3;
      x += gauss()*0.065; y += gauss()*0.08;
    } else if (p < 0.729){
      // A small echo of the voice ring suspended over her sternum.
      part = 4;
      const a = rnd()*2*Math.PI, r = 2.21+gauss()*(rnd()<0.86 ? 0.085 : 0.44);
      x = r*Math.cos(a); y = -19+r*Math.sin(a); z = 8+gauss()*0.24;
      light = 0.6+1.25*Math.pow(Math.cos(a+0.74),8);
    } else if (p < 0.784){
      // Six fine streamlines. Store path coordinates in the target texture.
      part = 6;
      x = rnd(); y = Math.floor(rnd()*6); z = gauss()*0.003;
      light = 0.6+1.4*rnd();
    } else {
      // A high-neck mantle fitted to the rib cage. The collar and the
      // folds sweeping down from the shoulders follow the same surface.
      part = 2;
      const t = rnd(), a = (rnd()-0.5)*Math.PI;
      const s = Math.sin(a), c = Math.cos(a);
      const shoulder = 1/(1+Math.exp(43*(0.232-t)));
      const rib = Math.exp(-((t-0.545)**2)/0.062);
      const waist = Math.max(0,t-0.72)/0.28;
      const width = 4.1+shoulder*(12.9-4.2*waist-0.65*rib);
      x = width*s;
      y = -7-34*t-1.9*s*s*shoulder;
      z = (3.3+shoulder*(3.2+3.6*rib))*c-2.7+shoulder*1.2;
      // Paired curves across the front of the mantle, below the collar.
      const arc = Math.exp(-((t-0.56-0.084*Math.cos(6.5*(Math.abs(s)-0.42)))**2)*1100);
      z += rib*c*(1.6-2.2*Math.exp(-s*s*19));
      const collar = Math.exp(-((t-0.26+0.038*Math.abs(s))**2)*2700);
      const fold = Math.cos(40*Math.abs(s)+22*t+2*Math.sin(t*9));
      z += 0.46*collar+0.22*fold*shoulder;
      light = (0.49+0.56*Math.max(0,-s)+0.39*shoulder+0.92*arc+1.45*collar+
               0.6*shoulder*Math.pow(Math.max(0,fold),5))*(1-waist);
      if (y>-9.5) light *= 0.12;
      if (rnd()<0.35*waist) part = 3;
    }
    // Flag zero, extended palette: 64 levels of light per moving part.
    const shade = Math.max(0,Math.min(63,Math.round(light*20)));
    buf[i*4] = part === 6 ? x : x*0.033;
    buf[i*4+1] = part === 6 ? y : y*0.033+0.25;
    buf[i*4+2] = part === 6 ? z : -z*0.033;
    buf[i*4+3] = 16*(32+64*part+shade);
  }
}

// The offline performance loops. A connected mirror always follows its own
// conversation, keeping her present for as long as the scene is on stage.
function ghostPose(seconds, state, level, demo){
  const t = demo ? seconds % 18 : seconds;
  if (demo){
    state = t < 4 ? 'ambient' : t < 7 ? 'listen' : t < 10 ? 'think' : t < 15 ? 'speak' : 'ambient';
    level = (0.5+0.5*Math.sin(t*4.7))*Math.abs(Math.sin(13*t)+0.28*Math.sin(21*t));
  }
  const listen = +(state === 'listen'), think = +(state === 'think');
  const voice = state === 'speak' ? Math.min(1,level) : 0;
  const ease = x => {
    const u = Math.max(0,Math.min(x,1));
    return u*u*(3-2*u);
  };
  const phase = (ghostExit == null ? 1 : ease((ghostExit-seconds)/1.35))*ease((t-0.7)/3.1)*(demo ? ease((18-t)/2.8) : 1);
  // Asymmetric lid timing, including occasional paired blinks.
  const beat = seconds % 13.7;
  const blink = Math.max(...[3.6,6.93,7.29,11.8].map(at =>
    ease((beat-at+0.09)/0.09)*ease((at+0.19-beat)/0.19)));
  const speak = +(state === 'speak');
  // Eyes acquire a target first. She returns to eye contact between
  // phrases, then shoulders and the base of the neck catch up.
  const glance = Math.tanh(4*Math.sin(seconds*1.26))*0.17;
  const yaw = (0.11+0.28*Math.sin(seconds*0.76))*(1-listen-think-speak)
    -think*(0.52+0.07*Math.sin(seconds*2.2))+speak*glance+0.025*listen;
  const gaze = -0.014*Math.tanh(yaw*3)+0.003*Math.tanh(9*Math.sin(seconds*2.1));
  const inhale = Math.sin(seconds*1.36-0.4)+0.16*Math.sin(seconds*2.72);
  const emphasis = Math.max(0,Math.sin(seconds*3.72))**5;
  const nod = 0.12*emphasis*(listen+speak);
  const brow = 0.46*listen+0.58*think+0.64*speak*emphasis;
  const smile = 0.18+0.55*listen+0.29*speak*(1-voice);
  const pitch = 0.045*Math.sin(seconds*1.8)+-0.038*listen+0.144*think+0.043*voice-nod-0.26*(1-phase);
  const tilt = 0.044*Math.sin(seconds*1.07)-0.105*listen+0.09*think;
  return {phase, blink, yaw, pitch, tilt, listen, think, speak, voice, gaze, brow, smile, inhale, chest:yaw*0.37};
}

// Ease the large joints independently of the quicker lids and jaw.
function ghostStep(seconds, dt, state, level, demo){
  const pose = ghostPose(seconds,state,level,demo);
  if (ghostPrevious){
    for (const key of ['yaw','pitch','tilt','listen','think','speak','brow','smile','gaze','chest']){
      pose[key] += (ghostPrevious[key]-pose[key])*Math.exp(-dt*(key==='gaze' ? 30 : key==='chest' ? 2.5 : 5.5));
    }
  }
  ghostPrevious = pose;
  return pose;
}
