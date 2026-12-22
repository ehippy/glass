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
    const p = rnd()*1.39, side = rnd()<0.5 ? -1 : 1;
    let x,y,z,light,part = 0;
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
    } else if (p < 0.827){
      // Locks start at an off-centre part, arc over the temples and
      // separate into long, windblown filaments.
      part = 1;
      const strand = Math.floor(rnd()*63), phase = strand*2.4;
      const t = rnd(), fall = Math.max(0,t-0.29)/0.71;
      const a = Math.min(t/0.29,1)*Math.PI/2;
      const width = 8.65+1.35*Math.sin(phase);
      x = -1.8*Math.cos(a)+side*(width*Math.sin(a)+fall*(4+3*Math.cos(phase)+2*Math.sin(9*t+phase)));
      y = 2+Math.cos(a)*(8+1.2*Math.sin(phase))-fall*(34+8*Math.sin(phase));
      z = 2.8+3*Math.cos(phase)+fall*4*Math.sin(phase);
      light = (0.83+2.65*Math.pow(Math.abs(Math.sin(strand*7)),12))*(1-0.34*fall);
      if (rnd()<0.19) part = 3;
      x += gauss()*0.065; y += gauss()*0.08;
    } else if (p < 0.881){
      // A broken aureole behind the hair, brightest at the crown.
      part = 4;
      const a = (rnd()-0.5)*4.3, outer = rnd()<0.26;
      const r = (outer ? 15.6 : 14.7)+gauss()*(rnd()<0.8 ? 0.055 : 0.51);
      x = r*Math.sin(a); y = 1.4+r*Math.cos(a); z = -5;
      light = (outer ? 0.72 : 1.92)*Math.max(0,Math.cos(a*0.73))**0.65;
    } else if (p < 0.921){
      // Six fine streamlines. Store path coordinates in the target texture.
      part = 6;
      x = rnd(); y = Math.floor(rnd()*6); z = gauss()*0.003;
      light = 0.6+1.4*rnd();
    } else {
      // Sample one continuous relief from throat to waist. The veil
      // follows the surface, with long folds pooling below the bust.
      part = 2;
      const t = rnd(), shoulder = 1/(1+Math.exp(38*(0.239-t)));
      const width = 3.77+shoulder*(12.6-5.7*Math.max(0,t-0.36));
      const s = 2*rnd()-1;
      x = width*s;
      y = -7-33*t-3.2*s*s*shoulder;
      const c = Math.sqrt(1-s*s);
      const u = (Math.abs(x)-6.22)/5.82;
      const v = (y+24.4)/(y < -24.4 ? 5.1 : 7.5);
      const d = u*u+v*v, volume = Math.exp(-0.83*d*d);
      const slope = 3.32*d*volume;
      const nx = Math.sign(x)*u*slope+0.42*s, ny = v*slope;
      const diffuse = Math.max(0,(0.49+0.86*ny-0.27*nx)/Math.hypot(1,nx,ny));
      const clavicle = Math.exp(-((y+15.7-1.6*Math.sin(3*Math.abs(s)))**2)*3);
      const drape = Math.cos(3.1*(y-0.54*Math.abs(x)+2.3*volume));
      const fade = Math.min(1,Math.max(0,(y+39)/9));
      z = (3.8+3.4*shoulder)*c-2.5+5.75*volume+0.18*drape+0.42*clavicle;
      light = (0.24+1.85*diffuse**2+0.74*clavicle+0.22*Math.abs(s)**8)*fade;
      if (y < -23) light += 0.54*Math.max(0,drape)**6*fade;
      if (y > -9.5) light *= 0.1;
      if (rnd()>fade) part = 3;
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
