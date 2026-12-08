const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm');
const html=fs.readFileSync(require('node:path').join(__dirname,'../page/turned.html'),'utf8');
const script=html.match(/<script>([\s\S]*?)<\/script>/)[1];

test('a frame lost to a restart loads again once glassd answers',async()=>{
 let tick,up=true,healthy=true;const loads=[];
 const frame={set src(v){loads.push(v);},contentWindow:{get location(){if(up)return {pathname:'/pixels.html'};throw new Error('cross-origin');}}};
 vm.runInNewContext(script,{URLSearchParams,location:{search:'?turn=-90&kiosk=1'},
  document:{documentElement:{style:{setProperty(){}}},getElementById:()=>frame},
  setInterval:f=>{tick=f;},fetch:async()=>{if(!healthy)throw new Error('refused');return {ok:true};}});
 assert.deepEqual(loads,['/pixels.html?kiosk=1']);
 await tick();await tick();assert.equal(loads.length,1,'a healthy frame is left alone');
 up=false;healthy=false;
 await tick();await tick();await tick();assert.equal(loads.length,1,'not while glassd is down');
 healthy=true;
 await tick();assert.deepEqual(loads[1],'/pixels.html?kiosk=1');
 await tick();assert.equal(loads.length,2,'one miss can be a load in progress');
 up=true;await tick();await tick();assert.equal(loads.length,2);
});
