'use strict';

// Geometry and the dust sampled from it share this deformation. Coordinates
// are metres relative to the character's head joint (+Z towards the viewer).
const portraitTransform = `
uniform vec4 uGhost, uHead, uExpression, uMouth;
uniform float uInhale, uTime;
mat2 swivel(float a){float c=cos(a),s=sin(a);return mat2(c,s,-s,c);}
vec3 orient(vec3 p,float head){
  p.xz = swivel(uHead.x*head+uExpression.w*(1.0-head))*p.xz;
  p.yz = swivel(-uHead.y*head)*p.yz;
  p.xy = swivel(uHead.z*head)*p.xy;
  return p;
}
vec3 place(vec3 p,float head,bool hair){
  float freeTip = hair ? smoothstep(0.0,0.26,-p.y+0.06) : 0.0;
  p.y -= freeTip*freeTip*(0.069+0.021*sin(p.x*127.0)+0.025*cos(p.z*109.0));
  p.x += freeTip*0.025*sin(uTime*1.53+p.y*23.0+p.z*16.0);
  p.z += freeTip*0.052*smoothstep(0.01,0.08,p.z);
  p.z += freeTip*0.013*cos(uTime*1.28+p.y*19.0);
  p.z += (1.0-head)*0.007*uInhale;
  p = orient(p,head);
  p.x += 0.006*sin(uTime*0.84);
  p.y += 0.006*uInhale;
  p.z += head*uGhost.x*0.019;
  return vec3(p.x,p.y,-p.z)*2.60+vec3(0.0,0.20,0.0);
}`;

const portraitVS = `#version 300 es
precision highp float;
layout(location=0) in vec3 xyz;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 info;
layout(location=3) in vec2 uv;
layout(location=4) in vec3 blink;
layout(location=5) in vec3 eyebrows;
layout(location=6) in vec3 jaw;
layout(location=7) in vec3 smile;
layout(location=8) in vec3 pucker;
layout(location=9) in vec3 stretch;
uniform float uAspect;
out vec3 n, local;
out vec2 st;
flat out int kind;
${portraitTransform}
void main(){
  kind=int(info.x);
  local=xyz/30000.0;
  vec3 morph=blink*uHead.w+eyebrows*uExpression.y+jaw*uMouth.x*(1.0-uMouth.w)+
      smile*uExpression.z+pucker*uMouth.y+stretch*uMouth.z;
  float weight=info.y/255.0;
  n=orient(normal,weight);
  st=uv;
  vec3 p=place(local+morph/3000.0,weight,kind==1);
  gl_Position=vec4(p.x/uAspect,p.y,p.z,1.0+0.45*p.z);
}`;

const portraitFS = `#version 300 es
precision highp float;
in vec3 n,local;
in vec2 st;
flat in int kind;
uniform sampler2D uMasks;
uniform vec4 uExpression,uGhost;
uniform float uLight,uTime;
out vec4 color;
void main(){
  vec3 N=normalize(n);

  if(kind==1||kind==4||kind==5){
    float row=kind==1 ? 0.0 : float(kind-3);
    float mask=texture(uMasks,vec2(st.x,(row+st.y)/3.0)).r;
    if(mask<(kind==4 ? 0.63 : 0.34)) discard;
  }
  float rim=pow(max(0.0,1.0-abs(N.z)),2.3);
  float moon=max(0.0,dot(N,normalize(vec3(-0.69,0.64,0.35))));
  float bounce=max(0.0,dot(N,normalize(vec3(0.8,0.15,0.12))));
  vec3 silver=vec3(0.65,0.83,1.0);
  vec3 light=vec3(0.047,0.047,0.11)+silver*moon*0.62+vec3(0.45,0.30,0.76)*bounce*0.6;
  light+=rim*vec3(0.43,0.69,1.0);
  if(kind==1){
    float strand=0.73+0.27*sin(430.0*st.x+sin(st.y*17.0));
    light*=strand*(0.52+0.8*rim);
    light+=vec3(0.18,0.14,0.095)*pow(abs(sin(510.0*st.x)),12.0)*max(0.0,N.y+0.27);
  } else if(kind==2){
    light*=vec3(0.39,0.35,0.62);
    light+=vec3(0.56,0.36,0.19)*rim;
  } else if(kind==3){
    vec2 eye=local.xy-vec2(sign(local.x)*0.031,0.082);
    eye.x-=uExpression.x*0.23;
    float iris=1.0-smoothstep(0.005,0.0063,length(eye));
    light=mix(silver*0.30,vec3(0.09,0.32,0.44),iris);
    light*=0.12+0.88*smoothstep(0.0028,0.0042,length(eye));
    light+=1.0-smoothstep(0.0005,0.0016,length(eye-vec2(-0.001,0.002)));
  } else if(kind>=4) light*=kind<6 ? 0.26 : 0.46;
  vec3 hash=fract(gl_FragCoord.xyx*0.1031);
  hash+=dot(hash,hash.yzx+33.33);
  float grain=fract((hash.x+hash.y)*hash.z);
  float fade=smoothstep(-0.34,-0.18,local.y)*(1.0-smoothstep(0.132,0.22,abs(local.x)));
  float form=smoothstep(0.55,1.0,uGhost.w);
  color=vec4(light*uLight*fade*form*(0.75+0.28*grain),1.0);
}`;

let portraitMesh;
function loadPortrait(){
  if (portraitMesh) return portraitMesh;
  const [vertices,triangles,alpha] = portraitData.map(s=>Uint8Array.fromBase64 ? Uint8Array.fromBase64(s) : Uint8Array.from(atob(s),c=>c.charCodeAt(0)));
  portraitMesh = {vertices,indices:new Uint16Array(triangles.buffer),alpha};
  return portraitMesh;
}
function preparePortrait(){
  const mesh=loadPortrait();
  if (mesh.vao) return;
  mesh.program=program(portraitVS,portraitFS);
  mesh.vao=gl.createVertexArray();
  gl.bindVertexArray(mesh.vao);
  gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER,mesh.vertices,gl.STATIC_DRAW);
  function field(index,size,type,offset,unit=false){
    gl.enableVertexAttribArray(index);
    gl.vertexAttribPointer(index,size,type,unit,36,offset);
  }
  field(0,3,gl.SHORT,0);
  field(1,3,gl.BYTE,6,true);
  field(2,2,gl.UNSIGNED_BYTE,9);
  field(3,2,gl.UNSIGNED_SHORT,12,true);
  for(let k=0;k<6;k++) field(4+k,3,gl.BYTE,16+3*k);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,gl.createBuffer());
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,mesh.indices,gl.STATIC_DRAW);
  gl.bindVertexArray(EMPTY);
  mesh.masks=makeTex(256,768,gl.R8,gl.RED,gl.UNSIGNED_BYTE,gl.LINEAR,mesh.alpha);
}

function portraitUniforms(p,pose,mouth){
  gl.uniform4fv(L(p,'uMouth'),mouth);
  f4(p,'uGhost',pose.listen,pose.think,pose.voice,pose.phase);
  f4(p,'uExpression',pose.gaze,pose.brow,pose.smile,pose.chest);
  f1(p,'uInhale',pose.inhale);
  f4(p,'uHead',pose.yaw,pose.pitch,pose.tilt,pose.blink);
}

function drawPortrait(pose,mouth){
  if(pose.phase<=0.55)return;
  preparePortrait();
  const {program:p,vao,masks,indices}=portraitMesh;
  gl.disable(gl.BLEND);
  gl.enable(gl.DEPTH_TEST);
  gl.clear(gl.DEPTH_BUFFER_BIT);
  gl.useProgram(p);
  portraitUniforms(p,pose,mouth);
  f1(p,'uTime',tAll);
  f1(p,'uAspect',aspect);
  f1(p,'uLight',brightNow*night);
  bindTex(6,masks,p,'uMasks');
  gl.bindVertexArray(vao);
  gl.drawElements(gl.TRIANGLES,indices.length,gl.UNSIGNED_SHORT,0);
  gl.bindVertexArray(EMPTY);
  gl.disable(gl.DEPTH_TEST);
  gl.enable(gl.BLEND);
}
