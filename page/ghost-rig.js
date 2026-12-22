'use strict';

// Each bone maps a unit cylinder onto the segment between its joints.
// Columns carry the two transverse radii, the bone vector and the joint.
// Both hands share one topology, mirrored around the sagittal plane.
const ghostBones = new Float32Array(36*16);
function ghostArms(t, pose){
  const handScale = 1.58;
  const {listen,think,speak,voice} = pose;
  const cross = ([a,b,c],[x,y,z]) => [b*z-c*y,c*x-a*z,a*y-b*x];
  const unit = v => { const len = Math.hypot(...v); return v.map(x => x/len); };
  const add = (a,b,k=1) => a.map((x,i) => x+b[i]*k);
  let bone = 0;
  function link(from,to,r,w=r,normal=[0,0,1]){
    const axis = add(to,from,-1);
    const u = unit(cross(axis,normal)), v = unit(cross(u,axis));
    ghostBones.set([...u.map(x=>x*r),0,...axis,0,...v.map(x=>x*w),0,...from,1],16*bone++);
  }
  for (const side of [-1,1]){
    const right = side === 1;
    const offer = speak*(0.52+0.38*Math.sin(2.4*t+side)+0.1*voice);
    const reach = right ? think : 0;
    const lift = 0.14*listen+0.17*Math.sin(t*1.22+side)+offer*0.32;
    const shoulder = [side*0.448,-0.32+0.016*Math.sin(t*1.48),0.04];
    const wrist = [side*(0.321+0.042*Math.sin(t*1.6+side)-0.072*reach),
                   -0.795+lift*0.46+0.32*reach,-0.348-0.066*offer];
    // Two-bone IK with an outward elbow pole.
    const delta = add(wrist,shoulder,-1), d = Math.hypot(...delta);
    const axis = unit(delta), pole = [side,-2,0.15];
    const bend = unit(cross(axis,cross(pole,axis)));
    const along = (0.45**2-0.41**2+d*d)/(2*d);
    const elbow = add(add(shoulder,axis,along),bend,Math.sqrt(Math.max(0,0.45**2-along**2)));
    link(shoulder,elbow,0.094);
    link(elbow,wrist,0.08);
    const angle = 0.53+0.45*offer+0.17*Math.sin(1.7*t)-0.39*reach;
    const forward = [-side*Math.sin(angle),Math.cos(angle),0];
    const across = [side*Math.cos(angle),Math.sin(angle),0];
    const palm = add(wrist,forward,handScale*0.128);
    link(wrist,palm,handScale*0.062,handScale*0.025);
    for (let digit=0;digit<5;digit++){
      const thumb = digit===0;
      const offset = handScale*(thumb ? 0.042 : (2.5-digit)*0.027);
      let joint = add(thumb ? add(wrist,forward,handScale*0.046) : palm,across,offset);
      const length = handScale*[0.099,0.114,0.121,0.108,0.087][digit];
      const spread = thumb ? 0.95 : (2.5-digit)*(0.135+0.09*offer);
      const dir = add(forward.map(x=>x*Math.cos(spread)),across,Math.sin(spread));
      const curl = 0.23+digit*0.064-0.17*offer+0.08*Math.sin(2*t+digit)-0.23*reach;
      for(let j=0;j<3;j++){
        const a = curl*(j+0.28);
        const tangent = [dir[0]*Math.cos(a),dir[1]*Math.cos(a),Math.sin(a)];
        const end = add(joint,tangent,length*[0.45,0.31,0.24][j]);
        link(joint,end,handScale*((thumb ? 0.016 : 0.0125)-0.0015*j));
        joint = end;
      }
    }
  }
  return ghostBones;
}

// Approximate speech gestures from the timed caption. The audio envelope
// controls the jaw; consonant closures and lip rounding anticipate the beat.
let ghostLine = null;
function ghostSpeech(text,ms,now){
  const units = String(text).toLowerCase().match(/th|sh|ch|ee|oo|ou|ow|[a-z]|[,.:!?]/g);
  ghostLine = units && ms>0 ? {units,ms,now} : null;
}
function ghostMouth(now,voice,demo){
  let unit = '';
  if (demo) unit = 'welcome back'.charAt(Math.floor(now/105)%12);
  else if (ghostLine){
    const {units,ms,now:start} = ghostLine;
    unit = units[Math.floor((now-start+35)*units.length/ms)] || '';
  }
  const round = /^(oo|o|u|ou|ow|w|sh|ch)$/.test(unit);
  const spread = /^(ee|e|i|s|z)$/.test(unit);
  const seal = /^[mbp]$/.test(unit);
  return [seal ? 0 : voice*(spread ? 0.48 : round ? 0.7 : 1),
          round ? voice : 0, spread ? voice : 0, seal ? 1 : 0];
}
