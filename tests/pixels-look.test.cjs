// How the page draws at the mirror's own size. Both of these were worked out against a browser
// window and came apart on the panel: the sheet centred every canvas (so the seven-day board's
// icons left their rows for one blob in the middle of the glass), and a dot was 2.6 device pixels
// whatever the canvas (so the same swarm, over six times the area, thinned to a dusting).
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const read=f=>fs.readFileSync(path.join(__dirname,'..',f),'utf8');

// ---------- the sheet ----------
const rules=[...read('page/pixels.css').replace(/\/\*[\s\S]*?\*\//g,'').matchAll(/([^{}]+)\{([^{}]*)\}/g)]
  .flatMap(m=>m[1].split(',').map(sel=>({sel:sel.trim(),decl:m[2]})))
  .filter(r=>r.sel&&!r.sel.includes('@')&&!r.sel.includes('{'));
const compound=s=>{
  const m=/^([a-zA-Z][\w-]*)?((?:[#.][\w-]+|\[[\w-]+\])*)$/.exec(s);
  if(!m)return null;
  const p=m[2]?(m[2].match(/[#.][\w-]+|\[[\w-]+\]/g)||[]):[];
  return {tag:m[1]||null,ids:p.filter(x=>x[0]==='#').map(x=>x.slice(1)),
          cls:p.filter(x=>x[0]==='.').map(x=>x.slice(1)),attrs:p.filter(x=>x[0]==='[').map(x=>x.slice(1,-1))};
};
const one=(c,el)=>(!c.tag||c.tag===el.tag)&&c.ids.every(i=>i===el.id)&&
  c.cls.every(k=>el.cls.includes(k))&&c.attrs.every(a=>el.attrs.includes(a));
// Descendant selectors only, which is all this sheet puts on a canvas; `>` and `:` never match.
// `ancestors` is the element's chain, nearest first, flat.
const matches=(sel,el)=>{
  const parts=sel.split(/\s+/).map(compound);
  if(parts.some(p=>!p)||!one(parts[parts.length-1],el))return false;
  for(let i=parts.length-2,next=0;i>=0;i--){
    const at=el.ancestors.slice(next).findIndex(a=>one(parts[i],a));
    if(at<0)return false;
    next=next+at+1;
  }
  return true;
};
const weight=sel=>sel.split(/\s+/).reduce((n,c)=>n
  +1e4*((c.match(/#[\w-]+/g)||[]).length)          // ids, then classes and attributes, then tags
  +100*((c.match(/\.[\w-]+|\[[\w-]+\]/g)||[]).length)
  +(/^[a-zA-Z]/.test(c)?1:0),0);
// What the sheet decides for one element: every declaration that wins its property.
const computed=el=>{
  const won={},rank={};
  for(const r of rules){
    if(!matches(r.sel,el))continue;
    for(const d of r.decl.split(';')){
      const [prop,value]=d.split(':').map(s=>s&&s.trim());
      if(!prop||value===undefined)continue;
      const w=weight(r.sel);
      if(w>=(rank[prop]||0)){rank[prop]=w;won[prop]=value;}
    }
  }
  return won;
};
const page=[{tag:'body',id:'',cls:[],attrs:[],ancestors:[]},{tag:'html',id:'',cls:[],attrs:[],ancestors:[]}];
const picture={tag:'canvas',id:'c',cls:[],attrs:[],ancestors:page};
const words={tag:'canvas',id:'widgetText',cls:[],attrs:[],ancestors:page};
const weekIcon={tag:'canvas',id:'',cls:[],attrs:['data-icon'],ancestors:[
  {tag:'span',id:'',cls:['icon'],attrs:[],ancestors:[]},
  {tag:'div',id:'',cls:['day'],attrs:[],ancestors:[]},
  {tag:'div',id:'weekForecast',cls:[],attrs:[],ancestors:[]},
  {tag:'div',id:'layer',cls:[],attrs:[],ancestors:[]},...page]};

test('only the full-screen canvases are pulled to the centre: a widget keeps its own icons in place',()=>{
 for(const c of [picture,words]){
  const s=computed(c);
  assert.equal(s.position,'absolute',`${c.id} has to cover the glass from edge to edge`);
  assert.equal(s.left,'50%');assert.equal(s.top,'50%');
 }
 const icon=computed(weekIcon);
 assert.notEqual(icon.position,'absolute','an icon yanked out of its row stacks the whole week up');
 assert.equal(icon.width,'44px');
});

// ---------- the dots ----------
const pxExpr=/f1\(pPts,\s*'uPx',\s*([^;]+)\);/.exec(read('page/frame.js'))[1];
const px=(H,DPR)=>vm.runInNewContext(`(${pxExpr})`,{H,DPR});

test('a dot is sized against the canvas, so the ink is as thick on the panel as in a window',()=>{
 assert.equal(px(768,1),2.6,'the window the look was tuned at is left alone');
 assert.equal(px(1920,1),6.5,'the mirror paints the same swarm over 1920 of them');
 assert.equal(px(1536,2),px(768,1)*2,'and ?dpr=2 still doubles the dots for its own render scale');
 assert.equal(px(1920,1)/px(768,1),1920/768,'nothing but the canvas height moves between the two');
});

// Scaling the scene's dots for the panel scaled the widget swarm with them, and a sparkline drawn by
// 6.5 px dots tracing a hairline stroke turned to a smeared bar on the mirror within a day of shipping.
const pxWExpr=/f1\(pPts,\s*'uPxW',\s*([^;]+)\);/.exec(read('page/frame.js'))[1];
const pxw=(H,DPR)=>vm.runInNewContext(`(${pxWExpr})`,{H,DPR});

test('a widget mark keeps its view-sized dot whatever the canvas is',()=>{
 assert.equal(pxw(1920,1),2.6,'the mirror draws it no fatter than the window it was tuned in');
 assert.equal(pxw(1536,2),pxw(768,1)*2,'and ?dpr=2 still doubles it for its own render scale');
 assert.equal(pxw(1920,1),px(768,1),'no canvas height moves it at all');
 const vs=read('page/gl.js');
 assert.match(vs,/gl_PointSize\s*=\s*\(widget \? uPxW : uPx\)/,'and the shader picks the widget size for the widget swarm');
 assert.ok(vs.indexOf('bool widget')<vs.indexOf('gl_PointSize'),'which it knows before the size is set');
});

// ---------- staying in the container ----------
// The ink pass shows every word the canvas is painted, wherever it lands (see the INK pass in
// frame.js), and the full-screen pass made a widget's place on the glass its only border. A full
// TODAY list painted its last wrapped rows past the shelf's bottom edge, which itself reached 32 px
// into the corner gauges' box: the list read through Glass health's readings, 2026-12-11. The shelf
// now stops above a bottom corner's tall box, a list's rows stop at the box's edge, and every
// widget paints inside a clip of its own place.
const wsrc=read('page/widgets.js');
const WY=+(/const WX = \d+, WY = (\d+)/.exec(wsrc)||[,'64'])[1];
const CGH=+(/const CORNER_GAUGE_H = (\d+)/.exec(wsrc)||[,'118'])[1];
const shelfHExpr=/height:(Math\.min\(Math\.round\(tc\.CH \* 0\.25\), [^;]+?\)),\s*right:false/.exec(wsrc)[1];
const shelfH=(CH)=>vm.runInNewContext(`(${shelfHExpr})`,
  {tc:{CH},y:Math.round(CH*0.60),WY,CORNER_GAUGE_H:CGH});
const rowFitExpr=/const boxRowFit = b => (Math[^;]+);/.exec(wsrc)[1];
const rowFit=b=>vm.runInNewContext(`(${rowFitExpr})`,{b});

test('the shelf box stops above a bottom corner gauge case, so its rows read over nothing',()=>{
 assert.equal(shelfH(960),200,'the panel: 200 tall, bottom at 776');
 const y=576,shelfBottom=y+shelfH(960);
 const gaugeTop=960-WY-28-CGH+34;                    // see gaugeBox: it grows up from the corner
 assert.ok(shelfBottom<=gaugeTop-8,`shelf bottom ${shelfBottom} clears the gauge box at ${gaugeTop}`);
 // a tall narrow window (the old cap was pure CH/4): still no reach into the corner's box
 for(const CH of [768,1280]){const yy=Math.round(CH*0.60);
   assert.ok(yy+shelfH(CH)<=CH-(WY+28)-CGH+34-8,`and at CH ${CH}`);}
});

test('a list keeps its rows inside the box: paged rows, marked rows, and their swarm alike',()=>{
 assert.match(wsrc,/const ROW = 34, LINE = 22, room = b\.h - 68/,'a paged list rooms its wrapped tail in');
 assert.equal((wsrc.match(/\.slice\(0, boxRowFit\(b\)\)/g)||[]).length,2,
   'the marked rows are cut the same way for the words and for the swarm');
 for(const h of [100,120,150,200,240]){
   const lastRow=56+(rowFit({h})-1)*34;
   assert.ok(lastRow+12<=h,`box height ${h}: last row centre ${lastRow} keeps its tails in`);
 }
});

test('every widget paints inside a clip of its own place, and its marks inside the box',()=>{
 assert.match(wsrc,/const border = textRegion\(w\.slot\);\s*g\.save\(\); g\.beginPath\(\); g\.rect\(border\.x, border\.y, border\.w, border\.h\); g\.clip\(\)/,
   'words stop at the widget region: the shelf box, the center, the corner band');
 assert.match(wsrc,/if \(clipped\) g\.restore\(\);/,'and the pass leaves the canvas stack as it found it');
 assert.match(wsrc,/tc\.g\.beginPath\(\); tc\.g\.rect\(region\.x, region\.y, region\.w, region\.h\); tc\.g\.clip\(\);/,
   'sparklines, marks and rings stop at the box too');
});
