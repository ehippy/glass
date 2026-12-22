const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

test('ghost builds a finite portrait without writing into the effects pool', () => {
  const SCENE_END = 8192;
  const buf = new Float32Array((SCENE_END+1)*4).fill(NaN);
  let seed = 21;
  const rnd = () => (seed = seed*16807%2147483647)/2147483647;
  const source = ['portrait-data','portrait','ghost-rig','ghost'].map(file =>
    fs.readFileSync(require.resolve('../page/'+file+'.js'),'utf8')).join('\n');
  vm.runInNewContext(source+'\nghostPortrait()', {buf, SCENE_END, rnd, atob, gauss:()=>0});
  assert(buf.subarray(0,-4).every(Number.isFinite));
  assert(buf.subarray(-4).every(Number.isNaN));
  const parts = new Set();
  for (let i=3; i<SCENE_END*4; i+=4){
    assert.equal(buf[i]%16,0);
    parts.add(Math.floor((buf[i]/16-32)/64));
  }
  assert.deepEqual(parts,new Set([0,1,2,4,6]));
});

test('ghost performance loops only offline and tracks live speech and dismissal', () => {
  const context = vm.createContext({});
  vm.runInContext(fs.readFileSync(require.resolve('../page/ghost.js'),'utf8'),context);
  const pose = context.ghostPose;
  assert.equal(pose(18,'ambient',0,true).phase,0);
  assert.equal(pose(18,'ambient',0,false).phase,1);
  assert.equal(pose(20,'listen',0.9,false).voice,0);
  assert.equal(pose(20,'speak',0.9,false).voice,0.9);
  const a = context.ghostStep(21,1/60,'listen',0,false);
  const b = context.ghostStep(21.016,1/60,'think',0,false);
  assert(Math.abs(a.yaw-b.yaw)<0.08);
  vm.runInContext('ghostExit = 24',context);
  assert.equal(pose(24,'ambient',0,false).phase,0);
});

test('the eyes lead the chest and expressions stay finite throughout the performance', () => {
  const context = vm.createContext({});
  for (const name of ['ghost-rig','ghost']){
    vm.runInContext(fs.readFileSync(require.resolve('../page/'+name+'.js'),'utf8'),context);
  }
  const first = context.ghostStep(7,1/60,'listen',0,false);
  const turn = context.ghostStep(7.016,1/60,'think',0,false);
  assert(Math.abs(turn.gaze-first.gaze)>0.005);
  assert(Math.abs(turn.chest-first.chest)<0.01);
  for (let frame=0; frame<540; frame++){
    const t = frame/30;
    const pose = context.ghostStep(t,1/30,'ambient',0,true);
    assert(Object.values(pose).every(Number.isFinite));
  }
  context.ghostSpeech('boo',400,1000);
  assert.equal(context.ghostMouth(1000,0.8,false)[0],0);
  assert.equal(context.ghostMouth(1220,0.8,false)[1],0.8);
  assert.equal(context.ghostMouth(1500,0.8,false)[1],0);
});

test('the CC0 portrait has valid triangles, skinning and all six facial channels', () => {
  const context = vm.createContext({atob});
  for (const name of ['portrait-data','portrait']){
    vm.runInContext(fs.readFileSync(require.resolve('../page/'+name+'.js'),'utf8'),context);
  }
  const {vertices,indices,alpha} = context.loadPortrait();
  assert.equal(vertices.length%36,0);
  assert.equal(indices.length%3,0);
  assert(indices.length>30000 && indices.every(i=>i<vertices.length/36));
  assert.equal(alpha.length,256*256*3);
  const materials = new Set(), channels = new Set(), weights = new Set();
  for(let i=0;i<vertices.length;i+=36){
    materials.add(vertices[i+9]);
    weights.add(vertices[i+10]);
    for(let k=0;k<18;k++) if(vertices[i+16+k]) channels.add(Math.floor(k/3));
  }
  assert.equal(materials.size,8);
  assert.equal(channels.size,6);
  assert(weights.size>2);
});
