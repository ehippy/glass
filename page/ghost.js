'use strict';

let ghostExit = null, ghostPrevious = null;

// Sample the character's triangles, weighting by visible area. The solid
// pass handles fine facial features; dust collects in hair and fabric.
function ghostPortrait(){
  ghostExit = ghostPrevious = null;
  const {vertices,indices}=loadPortrait();
  const xyz=new Int16Array(vertices.buffer);
  const faces=[];
  let total=0;
  for(let i=0;i<indices.length;i+=3){
    const a=indices[i]*18,b=indices[i+1]*18,c=indices[i+2]*18;
    const kind=vertices[a*2+9];
    if(kind>2 || xyz[a+1]<-10300)continue;
    const area=Math.abs((xyz[b]-xyz[a])*(xyz[c+1]-xyz[a+1])-(xyz[b+1]-xyz[a+1])*(xyz[c]-xyz[a]));
    if(!area)continue;
    total+=area*(kind===1 ? 1.65 : 1);
    faces.push({a,b,c,kind,total});
  }
  for(let i=0;i<SCENE_END;i++){
    const j=i*4, pick=rnd();
    if(pick<0.085){
      const a=(rnd()-0.5)*4.3, r=0.57+gauss()*(rnd()<0.82 ? 0.002 : 0.022);
      buf[j]=r*Math.sin(a); buf[j+1]=0.346+r*Math.cos(a); buf[j+2]=0.165;
      buf[j+3]=16*(288+Math.round(28*Math.max(0,Math.cos(a*0.73))));
    } else if(pick<0.16){
      buf[j]=rnd(); buf[j+1]=Math.floor(6*rnd()); buf[j+2]=gauss()*0.003;
      buf[j+3]=16*(416+Math.floor(30*rnd()));
    } else {
      const target=rnd()*total;
      let lo=0,hi=faces.length-1;
      while(lo<hi){
        const k=(lo+hi)>>1;
        if(faces[k].total<target)lo=k+1; else hi=k;
      }
      const {a,b,c,kind}=faces[lo], r=Math.sqrt(rnd()), s=r*rnd();
      for(let k=0;k<3;k++)buf[j+k]=(xyz[a+k]*(1-r)+xyz[b+k]*(r-s)+xyz[c+k]*s)/30000;
      const fade=Math.min(1,Math.max(0,(buf[j+1]+0.34)*7));
      const light=kind===1 ? 15 : kind===2 ? 8 : 5;
      buf[j+3]=16*(32+64*kind+Math.round(light*fade*(0.2+1.5*rnd())));
    }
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
  const smile = 0.23+0.33*listen+0.29*speak*(1-voice);
  const pitch = 0.045*Math.sin(seconds*1.8)-0.038*listen+0.144*think+0.043*voice-nod-0.26*(1-phase);
  const tilt = 0.044*Math.sin(seconds*1.07)-0.071*listen+0.09*think;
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
