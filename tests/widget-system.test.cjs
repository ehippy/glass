const {test} = require('node:test');
const assert = require('node:assert/strict');
const {candidates,Scheduler,countdownText,DWELL_MS,SLOTS,smallForm,nowPlayingLayout} = require('../widget-system.js');
test('Now Playing stays centered and contained as widgets and text change', ()=>{
 for (const [top,bottom] of [[16,944],[186,944],[16,560],[186,560],[186,270]]) {
   for (const textHeight of [40,72,110]) {
     const layout = nowPlayingLayout({top,bottom,textHeight,coverLimit:260});
     const end = layout.textY + layout.textHeight;
     assert.ok(layout.artY >= top && end <= bottom);
     assert.equal(layout.artY - top, bottom - end);
     assert.equal(layout.textHeight,Math.min(textHeight,bottom-top));
     assert.equal(layout.cover,Math.max(0,Math.min(260,bottom-top-textHeight-16)));
     assert.equal(layout.textY - layout.artY - layout.cover,layout.cover ? 16 : 0);
   }
 }
});
test('Now Playing centers text alone and hides art when space is too tight', ()=>{
 assert.deepEqual(nowPlayingLayout({top:100,bottom:400,textHeight:72,coverLimit:0}),
   {artY:214,cover:0,textY:214,textHeight:72});
 assert.deepEqual(nowPlayingLayout({top:100,bottom:175,textHeight:72,coverLimit:260}),
   {artY:101.5,cover:0,textY:101.5,textHeight:72});
});
const now = 1000000;
const state = patch => ({scene:'ambient',timers:[],weather:null,weatherUntil:0,notes:[],external:[],...patch});
const external = (id, extra={}) => ({id,source:'test',kind:'stat',value:'3',label:id,expires_ms:now+100000,...extra});
const ids = list => list.map(w => w.id);

// the page as one text, as it was one file: pixels.html, then its own scripts in the order it loads them
const pageSource=()=>{
 const fs=require('node:fs'),path=require('node:path'),root=path.join(__dirname,'..');
 const html=fs.readFileSync(path.join(root,'pixels.html'),'utf8');
 return [html,...[...html.matchAll(/<script src="(page\/[^"]+)"/g)].map(m=>fs.readFileSync(path.join(root,m[1]),'utf8'))].join('\n');
};

test('all providers produce common kinds and policy-controlled tiers',()=>{
 const list = candidates(state({
   timers:[{label:'Pasta',ends_ms:now+30000}],
   weather:{temp:68,label:'Clear',icon:'sun'},weatherUntil:now+50000,
   notes:[{from:'hermes',level:'urgent',title:'Door open'}],
   network:[{title:'Offline',level:'offline'}],
   external:[external('temperature',{tier:'attention',priority:255}),external('train',{kind:'countdown',ends_ms:now+120000})],
 }),now);
 assert.deepEqual(list.map(w=>w.kind),['countdown','stat','message','message','stat','countdown']);
 assert.equal(list.find(w=>w.id==='local/timer').tier,'attention');
 assert.equal(list.find(w=>w.id==='sender/test/temperature').tier,'ambient');
 assert.equal(list.find(w=>w.id==='sender/test/train').tier,'activity');
 assert.equal(list.find(w=>w.id==='sender/test/temperature').priority,10);
});
test('attention and activity win over high-priority ambient; no overlapping slots',()=>{
 const s = new Scheduler();
 // under a full scene the shelf folds away, so everything competes for the four corners
 const list=candidates(state({scene:'weather',timers:[{label:'Pasta',ends_ms:now+200000}],
   notes:[{from:'h',level:'urgent',title:'Door'}],
   external:[external('noise',{priority:10}),external('train',{kind:'countdown',ends_ms:now+300000}),external('build',{tier:'activity'})]}),now);
 const shown=s.select(list,now);
 assert.equal(shown.length,4);assert.equal(new Set(shown.map(w=>w.slot)).size,4);
 assert(!ids(shown).includes('sender/test/noise'));
 assert(ids(shown).includes('sender/test/train'));
});
test('arrivals, removals and value updates preserve surviving slot assignments',()=>{
 const s=new Scheduler();
 const base=candidates(state({external:[external('a'),external('b')]}),now);
 const before=s.select(base,now);
 const after=s.select([...base,...candidates(state({notes:[{from:'h',level:'urgent',title:'Door'}]}),now)],now+1000);
 for(const w of before)assert.equal(after.find(x=>x.id===w.id).slot,w.slot);
 const updated=base.map(w=>({...w,data:{...w.data,value:'4'}}));
 const last=s.select(updated,now+2000);
 for(const w of before)assert.equal(last.find(x=>x.id===w.id).slot,w.slot);
});
test('overflow rotates only at dwell boundaries and never rotates pinned attention',()=>{
 const s=new Scheduler();
 const list=candidates(state({notes:[{from:'h',level:'urgent',title:'Door'}],external:Array.from({length:7},(_,i)=>external(String(i)))}),now);
 const first=s.select(list,now);
 assert.deepEqual(ids(s.select(list,now+DWELL_MS-1)),ids(first));
 const second=s.select(list,now+DWELL_MS);
 assert(second.some(w=>w.id==='local/notes'));
 assert.notDeepEqual(ids(second),ids(first));
 const seen=new Set([...ids(first),...ids(second),...ids(s.select(list,now+DWELL_MS*2))]);
 for(let i=0;i<7;i++)assert(seen.has(`sender/test/${i}`));
});
test('rotation deals each sweep shuffled, not in a fixed order (issue #48)',()=>{
 const list=candidates(state({external:Array.from({length:7},(_,i)=>external(String(i)))}),now);
 const firstDeal=rnd=>{const real=Math.random;Math.random=rnd;try{return ids(new Scheduler().select(list,now));}finally{Math.random=real;}};
 const a=firstDeal(()=>0.999),b=firstDeal(()=>0.001);
 assert.equal(a.length,4);assert.equal(b.length,4);
 // with the old fixed sort the two draws would be identical; only the shuffle can separate them
 assert.notDeepEqual(a,b);
});
test('a shuffled sweep still shows every ambient widget once before repeating',()=>{
 const s=new Scheduler();
 const list=candidates(state({external:Array.from({length:7},(_,i)=>external(String(i)))}),now);
 const seen=new Set();
 for(let d=0;d<3;d++)for(const w of s.select(list,now+d*DWELL_MS))seen.add(w.id);
 for(let i=0;i<7;i++)assert(seen.has(`sender/test/${i}`));
});
test('expiry, main-scene suppression, off and countdown completion',()=>{
 const input=state({scene:'timer',timers:[{ends_ms:now+10000,label:'Pasta'}],external:[external('expired',{expires_ms:now}),external('done',{kind:'countdown',ends_ms:now-1})]});
 const list=candidates(input,now);assert.deepEqual(ids(list),['sender/test/done']);
 assert.equal(list[0].tier,'ambient');assert.equal(list[0].data.value,'Done');
 assert.deepEqual(candidates({...input,scene:'off'},now),[]);
 assert.equal(countdownText(now+59000,now),'00:59');
 assert.equal(countdownText(now+60000,now),'01:00');
 assert.equal(countdownText(now+3600000,now),'1:00:00');
 assert.equal(countdownText(now+23*3600000+59*60000,now),'23:59:00');
 assert.equal(countdownText(now+(6*24+22)*3600000+1800000,now),'7d');        // 166.5 hours rounds up
 assert.equal(countdownText(now+7*86400000,now),'7d');
 assert.equal(countdownText(now+86401000,now),'2d');                          // one second past a day
 assert.equal(countdownText(now+86400000,now),'1d');                          // exactly a day: still days, not the clock
 assert.equal(countdownText(now+18*86400000+23*3600000,now),'19d');
 assert.equal(countdownText(now+366*86400000,now),'366d');
});

test('corner text uses a crisp canvas and countdown digits keep fixed positions',()=>{
 const fs=require('node:fs'),vm=require('node:vm');
 const html=pageSource();
 const source=html.slice(html.indexOf('// ---------- widgets: one model'),html.indexOf('let dockState ='));
 let particles=[],ink=[],swarmInk=[],weatherIcons=[];
 const path={beginPath(){},moveTo(){},lineTo(){},arc(){},fill(){},stroke(){},save(){},restore(){},rect(){},clip(){}};
 const g={...path,roundRect(){},setTransform(){},clearRect(x,y,w,h){
   ink=ink.filter(mark=>mark.x<x || mark.x>x+w || mark.y<y || mark.y>y+h);
 },drawImage(canvas,sx,sy,sw,sh,x,y,w,h){weatherIcons.push({x:x+w/2,y:y+h/2,w,h})},
 measureText(text){return {width:text.length*12}},fillText(text,x,y){ink.push({text,x,y})}};
 const context={GlassWidgets:require('../widget-system.js'),Date:{now:()=>1000000},cur:'ambient',timersLive:[],weatherNow:null,
   notesLive:[],externalWidgets:[],widgetPreferences:{},ROUNDED:'rounded',WIDGET_START:1000,WIDGET_N:4000,SCENE_END:1000,END:5000,SHELF_START:5000,SHELF_N:600,skyNow:null,agendaLive:[],
   toSim:(x,y)=>[x,y],
   // the crisp words go up as a texture in the page; here they stay the canvas the test reads
   INK_GL:false,DPR:1,window:{devicePixelRatio:2},canvas:{style:{width:'540px',height:'960px'}},aspect:540/960,
   matchMedia:()=>({matches:false}),
   document:{getElementById(){return {addEventListener(){},querySelector(){return {addEventListener(){}}}}},body:{appendChild(){}},createElement(){return {style:{},setAttribute(){},getContext(){return g}}}},
   PAL:{white:0},tint(){},away(){},agentColor(){return 0},drawAgentMark(){},drawAgentGlyph(){},
   BI:{ready:0},hasIcon(){return false},drawIcon(){return false},WEATHER_ICONS:['sun','moon','partly','cloud','fog','rain','snow','storm'],drawWeatherIcon(g,icon,x,y){weatherIcons.push({x,y})},harvest(){return []},
   fillFrom(...args){particles.push(args.slice(0,2))},
   textCanvas(){return {CW:540,CH:960,g:{...path,font:'',measureText(text){return {width:text.length*12}},drawImage(canvas,sx,sy,sw,sh,x,y,w,h){weatherIcons.push({x:x+w/2,y:y+h/2,w,h})},fillText(text,x,y){swarmInk.push({text,x,y})}}}},
 };
 vm.createContext(context);
 // the type scale the widget text is drawn in
 vm.runInContext(html.slice(html.indexOf('// ---------- type:'),html.indexOf('// ---------- end type')),context);
 vm.runInContext(html.split('\n').find(line=>line.startsWith('const padded =')),context);
 vm.runInContext(source,context);
 context.weatherGlyph=()=>({canvas:{},left:27,top:27,width:77,height:51});
 const widget=value=>({id:'sender/test/countdown',kind:'countdown',slot:'top-left',data:{label:'Train',value}});
 context.syncWidgets([widget('01:23')]);
 assert.equal(particles.length,0);assert(ink.some(x=>x.text==='Train'));
 const before=ink.filter(x=>x.text!=='Train').map(x=>x.x);
 context.syncWidgets([widget('01:22')]);
 assert.deepEqual(ink.filter(x=>x.text!=='Train').map(x=>x.x),before);
 assert.equal(particles.length,0);
 const longNote={id:'local/notes',kind:'message',slot:'bottom-left',data:{noteId:4,headline:'A longer note',body:'This note contains several complete sentences for the household. '.repeat(12),caption:'CODEX'}};
 context.syncWidgets([longNote]);
 const firstPage=ink.map(x=>x.text).join(' ');
 assert(firstPage.includes('A longer note'));assert(firstPage.includes('This note contains'));
 assert(!firstPage.includes('…'));assert(firstPage.includes('1/'));
 context.Date.now=()=>1015000;
 context.syncWidgets([longNote]);
 assert(ink.some(x=>x.text.includes('2/')));
 assert(ink.every(x=>x.y>=64 && x.y<=960-64));
 context.syncWidgets([]);assert.equal(ink.length,0);
 const weather=(value,slot)=>({id:'local/weather',kind:'stat',slot,data:{value,label:'Overcast',icon:'cloud'}});
 for(const slot of ['top-left','top-right','bottom-left','bottom-right']){
   for(const value of ['5°','55°','105°']){
     weatherIcons=[];particles=[];
     context.syncWidgets([weather(value,slot)]);
     assert.equal(particles[0][1]-particles[0][0],1000);
     const glyphs=ink.filter(x=>x.text!=='Overcast');
     const edge=Math.min(...glyphs.map(x=>x.x))-6;
     const icon=weatherIcons[0];
     assert(icon);
     assert(Math.abs(edge-(icon.x+icon.w/2)-12)<0.001);
     assert.equal(icon.h,54);
     assert.equal(icon.y,slot.startsWith('bottom') ? 877 : 73);
     const label=ink.find(x=>x.text==='Overcast');
     assert(label);
     const expectedX=slot.endsWith('right') ? 514 : edge;
     assert.equal(label.x,expectedX);
   }
 }

 const measure=g.measureText;
 g.measureText=text=>({width:text.length*8});
 const days=['Today','Mon','Tue','Wed','Thu','Fri','Sat'].map((label,i)=>({label,temp:i+41,icon:'cloud'}));
 const wk={id:'local/forecast',kind:'forecast_compact',data:{days}};
 for(const slot of SLOTS){
   weatherIcons=[];
   context.syncWidgets([{...wk,slot}]);
   assert.equal(ink[0].text,'7-DAY HIGHS');
   for(const {label,temp} of days){
     assert(ink.some(x=>x.text===label),label);
     assert(ink.some(x=>x.text===temp+'°'),String(temp));
   }
   assert.equal(weatherIcons.length,7);
   assert(ink.every(({x,y})=>(slot.endsWith('left') ? x<=270 : x>=270) &&
     (slot.startsWith('top') ? y<158 : y>=816 && y<936)));
 }

 g.measureText=measure;

 // A scene rebuild drops its slot records. The old center and shelf ink still has to be erased.
 context.cur='center_widget';
 const debug={id:'sender/glass/debug',kind:'list',slot:'center',data:{label:'Debug',items:Array.from({length:9},(_,i)=>({text:`Old turn in center ${i}`}))}};
 const headline={id:'sender/news/headlines',kind:'list',slot:'shelf',data:{label:'Headlines',items:[{text:'Old shelf text'}]}};
 context.buildWidgets([debug,headline]);
 assert(ink.some(mark=>mark.text==='Old turn in center 8'));
 assert(ink.some(mark=>mark.text==='Old shelf text'));
 context.cur='now_playing';
 context.buildWidgets([widget('01:22')]);
 assert(ink.some(mark=>mark.text==='Train'));
 assert(!ink.some(mark=>mark.text.startsWith('Old ')));
 assert(!vm.runInContext('widgetState.renderedText.has("sender/glass/debug")',context));
});

test('the Hermes corner keeps the headline, duration, and status',()=>{
 const hermes=external('hermes',{source:'glass',kind:'list',label:'Hermes',size:'medium',items:[
   {text:'Improved camera voice control',value:'Done · 3m',state:'ok'},
 ]});
 const [widget]=candidates(state({scene:'weather',external:[hermes]}),now);
 assert.equal(widget.kind,'message');
 assert.deepEqual(widget.data,{headline:'Improved camera voice control',caption:'DONE · 3M',source:'hermes',state:'ok'});
});
test('retired Axon widgets stay absent with old pins and retained data',()=>{
 const preferences={'local/agents':{pinned:true},'sender/axon/activity':{pinned:true}};
 const input=state({preferences,agents:[{source:'claude',state:'error'}],external:[
   external('activity',{source:'axon',kind:'trend'}),external('hermes',{source:'glass',kind:'list',items:[]}),
 ]});
 assert.deepEqual(ids(candidates(input,now)),['sender/glass/hermes']);
 assert(!require('../widget-system.js').catalog(input,now).some(w=>w.id==='local/agents'||w.id==='sender/axon/activity'));
});
test('household hide cannot conceal urgent notes and pins do not renew external TTL',()=>{
 const preferences={'local/notes':{hidden:true},'sender/test/old':{pinned:true}};
 assert.equal(candidates(state({preferences,notes:[{from:'h',level:'urgent',title:'Door'}]}),now)[0].tier,'attention');
 assert.equal(candidates(state({preferences,external:[external('old',{expires_ms:now-1})]}),now).length,0);
});

test('notes retain their full body and wrap sentences, paragraphs, and long Unicode words',()=>{
 const {wrapText}=require('../widget-system.js');
 const body='The build is ready for review. All checks passed. Please try the new notes view before the next release.';
 const note=candidates(state({notes:[{id:7,from:'codex',title:'Ready for review',body,level:'notice'}]}),now)[0];
 assert.equal(note.data.body,body);
 assert.equal(note.data.noteId,7);
 const lines=wrapText(body,24,text=>[...text].length);
 assert(lines.every(line=>[...line].length<=24));
 assert.equal(lines.join(' '),body);
 assert.deepEqual(wrapText('First paragraph.\nSecond paragraph.',50,text=>text.length),['First paragraph.','Second paragraph.']);
 const word='😀'.repeat(30);
 const split=wrapText(word,8,text=>[...text].length);
 assert.equal(split.join(''),word);
 assert(split.every(line=>[...line].length<=8));
});


const catalogEntry = (id,name,category='Day & Weather') => ({id,name,category,description:'Description',provider:'Glass'});
const builtinCatalog = [
 catalogEntry('local/weather','Current Weather'),
 catalogEntry('local/forecast','7-Day Forecast'),
 catalogEntry('local/agenda','Agenda'),
 catalogEntry('local/timer','Timers','Reminders'),
 catalogEntry('local/notes','Notes','Reminders'),
];
test('catalog uses stable names and keeps previews, availability, and templates separate',()=>{
 const {catalog,widgetTemplates}=require('../widget-system.js');
 const preferences={'local/timer':{pinned:true},'local/notes':{hidden:true}};
 const sonos={...catalogEntry('sender/sonos/now','Now Playing','Media'),provider:'Sonos'};
 const external=[{source:'sonos',id:'now',kind:'now_playing',title:'First track',expires_ms:now+10000}];
 const input=state({catalog:[...builtinCatalog,sonos],preferences,external});
 const cards=catalog(input,now);
 assert.equal(cards.find(c=>c.id==='local/timer').status,'Pinned');
 assert.equal(cards.find(c=>c.id==='local/notes').status,'Hidden');
 assert(cards.filter(c=>c.id.startsWith('local/')).every(c=>c.example && !c.preview));
 assert.equal(cards.at(-1).name,'Now Playing');
 assert.equal(cards.at(-1).headline,'First track');
 const changed=catalog({...input,external:[{...external[0],title:'Second track'}]},now);
 assert.equal(changed.at(-1).name,'Now Playing');
 assert.equal(changed.at(-1).headline,'Second track');
 assert(catalog(input,now+11000).at(-1).example);
 assert(cards.every(c=>!c.id.startsWith('template/')));
 assert(widgetTemplates.some(t=>t.name==='Countdown'));
 const live=catalog({...input,notes:[{title:'For later',body:'A full note',from:'mirror'}],
   timers:[{ends_ms:now+60000,label:'Tea'}]},now);
 assert.equal(live.find(c=>c.id==='local/notes').detail,'A full note');
 assert.equal(live.find(c=>c.id==='local/timer').preview,'01:00');
 assert(!live.find(c=>c.id==='local/timer').example);
});

test('pinned weather survives a fresh page and honors explicit placement changes',()=>{
 const scheduler=new Scheduler();
 const base={weather:{temp:55,label:'Cloudy',icon:'cloud'},weatherUntil:0,
   preferences:{'local/weather':{pinned:true,slot:'top-right'}}};
 const first=candidates(state(base),now);
 assert.equal(first.length,1);assert.equal(first[0].id,'local/weather');
 assert.equal(scheduler.select(first,now)[0].slot,'top-right');
 const moved={...base,preferences:{'local/weather':{pinned:true,slot:'bottom-left'}}};
 assert.equal(scheduler.select(candidates(state(moved),now+1000),now+1000)[0].slot,'bottom-left');
 assert.equal(candidates(state({...base,preferences:{'local/weather':{pinned:false}}}),now).length,0);
 assert.equal(candidates(state({...base,weather:null}),now).length,0);
 const occupied=candidates(state({...base,notes:[{from:'h',level:'urgent',title:'Door'}]}),now);
 const shown=new Scheduler().select(occupied,now);
 assert.equal(shown.find(w=>w.id==='local/weather').slot,'top-right');
 assert(shown.some(w=>w.id==='local/notes'));
 assert.equal(new Set(shown.map(w=>w.slot)).size,shown.length);
});


test('display telemetry reports committed renderer slots and painted text, not saved pins',()=>{
 const fs=require('node:fs'),vm=require('node:vm');
 const html=pageSource();
 const source=html.slice(html.indexOf('function reportScreen('),html.indexOf('// ---------- live feed from glassd ----------'));
 const sent=[];
 const widget={id:'local/weather',kind:'stat',slot:'bottom-left',data:{value:'55°',label:'Cloudy'}};
 const context={displaySocket:{readyState:1,send:message=>sent.push(JSON.parse(message))},screenReportAt:0,pendingScreenProbe:42,
   live:{on:true,state:'ambient'},widgetState:{slots:new Map([['bottom-left',{id:widget.id,widget}]]),renderedText:new Map([[widget.id,[{text:'55°',x:26,y:868}]]])},
   center:{toJSON:()=>({mode:'auto'})},cur:'ambient',gl:{isContextLost:()=>false},transT:2,stage:{content:null,dock:false},KIOSK:true,W:540,H:960,document:{visibilityState:'visible'},window:{},web:{},cameraPreview:{hidden:true},
   widgetGeometry:()=>({x:26,y:868,width:231}),GlassWidgets:require('../widget-system.js'),Date:{now:()=>now},
   timersLive:[],notesLive:[{from:'h',level:'urgent',title:'Door'}],externalWidgets:[],
   skyNow:{temp:40,label:'clear',icon:'sun',wind:5,wind_dir:180,is_day:true,hours:[{label:'1 PM',temp:42,icon:'sun'},{label:'3 PM',temp:44,icon:'partly'}]},
   weatherWidgetUntil:now+10000,weatherNow:{temp:55,label:'Cloudy'},widgetPreferences:{'local/notes':{pinned:true}},
   widgetCatalog:builtinCatalog,
   widgetInputs:()=>state({catalog:builtinCatalog,notes:context.notesLive,sky:context.skyNow,weather:context.weatherNow,preferences:context.widgetPreferences}),
   widgetScheduler:{reasons:new Map([['local/notes','no free corner: weather (small) takes all four']])}};
 vm.createContext(context);
 // the type scale the widget text is drawn in
 vm.runInContext(html.slice(html.indexOf('// ---------- type:'),html.indexOf('// ---------- end type')),context);
 vm.runInContext(source,context);
 context.reportScreen(1000);
 assert.equal(sent.length,1);const report=sent[0].report;
 assert.equal(report.probe,42);assert.equal(report.scene,'ambient');assert.equal(report.kiosk,true);
 assert.deepEqual(report.widgets.map(w=>w.id),['local/weather']);
 assert.equal(report.widgets[0].slot,'bottom-left');assert.equal(report.widgets[0].text[0].text,'55°');
 assert.equal(report.widgets[0].name,'Current Weather');assert.equal(report.widgets[0].label,'Cloudy');
 // the scheduler's own reason, when it has one
 assert.equal(report.omitted.find(w=>w.id==='local/notes').reason,'no free corner: weather (small) takes all four');
 // issue #11: with a fresh sky feed the forecast must not report 'no current data'
 assert.equal(report.omitted.find(w=>w.id==='local/forecast').reason,'not selected by scheduler');
 context.cur='weather_week';context.screenReportAt=-Infinity;context.reportScreen(1100);
 assert.equal(sent[sent.length-1].report.omitted.find(w=>w.id==='local/forecast').reason,'shown full screen');
 context.cur='ambient';
 context.reportScreen(1500);assert.equal(sent.length,2);
 context.document.visibilityState='hidden';context.screenReportAt=-Infinity;context.reportScreen(1600);
 assert.equal(sent[2].report.visible,false);
 context.cur='off';context.reportScreen(3000);assert.deepEqual(sent[3].report.widgets,[]);
});

test('Sonos and news each render a cover, and removing one keeps the other visible',()=>{
 const fs=require('node:fs'),vm=require('node:vm');
 const html=pageSource();
 const source=html.slice(html.indexOf('const widgetArt ='),html.indexOf('// Now playing: the music'));
 const images=[];
 const panel={style:{},querySelector:()=>({}),before:image=>images.push(image)};
 const slots=new Map([
   ['shelf-left',{widget:{data:{art:'/art/story.jpg'}}}],
   ['top-left',{widget:{data:{art:'/sonos/art?v=cover'}}}],
 ]);
 const context={cur:'ambient',widgetState:{slots},npArt:()=>({x:0,y:0,s:48}),widgetGeometry:()=>({}),
   document:{getElementById:()=>panel,createElement:()=>{
     const visible=new Set();
     return {style:{},getAttribute(){return this.src;},
       classList:{add:key=>visible.add(key),remove:key=>visible.delete(key),contains:key=>visible.has(key)}};
   }}};
 vm.createContext(context);
 vm.runInContext(source,context);
 context.syncArt();
 assert.deepEqual(images.map(image=>image.src),['/art/story.jpg','/sonos/art?v=cover']);
 images.forEach(image=>image.onload());
 assert.ok(images.every(image=>image.classList.contains('show')));
 slots.delete('shelf-left');
 context.syncArt();
 assert.equal(images[0].classList.contains('show'),false);
 assert.equal(images[1].classList.contains('show'),true);
});

test('the shelf: a wide widget takes both halves, and gives up half to something more urgent',()=>{
 const sky={hours:[{label:'1 PM',temp:58,icon:'cloud'},{label:'3 PM',temp:60,icon:'sun'}]};
 const alone=new Scheduler().select(candidates(state({sky}),now),now);
 assert.deepEqual(alone.map(w=>[w.id,w.slot,w.size]),[['local/forecast','shelf','wide']]);
 const shared=new Scheduler().select(candidates(state({sky,notes:[{id:1,from:'hermes',level:'notice',title:'Package'}]}),now),now);
 assert.deepEqual(shared.map(w=>[w.id,w.slot,w.size]),[['local/notes','shelf-left','medium'],['local/forecast','shelf-right','medium']]);
});
test('a shelf widget put in a corner goes there in its corner form',()=>{
 const external=[{id:'health',source:'glass',kind:'gauges',label:'Glass health',gauges:[{label:'CPU',value:30,text:'30%'}],size:'medium',expires_ms:now+100000}];
 const w=candidates(state({external,preferences:{'sender/glass/health':{pinned:true,slot:'top-left'}}}),now).find(x=>x.id==='sender/glass/health');
 assert.equal(w.size,'small');assert.equal(w.preferred,'top-left');assert.equal(w.kind,'gauges');assert.equal(w.data.gauges[0].text,'30%');
 // a size the household chose wins
 const big=candidates(state({external,preferences:{'sender/glass/health':{pinned:true,slot:'top-left',size:'wide'}}}),now).find(x=>x.id==='sender/glass/health');
 assert.equal(big.size,'wide');
 // a saved scene's corner does the same, even over a size the household chose
 const scene=candidates(state({external,sceneWidgets:{'sender/glass/health':'top-right'},preferences:{'sender/glass/health':{pinned:true,slot:'top-left',size:'large'}}}),now).find(x=>x.id==='sender/glass/health');
 assert.equal(scene.size,'small');assert.equal(scene.preferred,'top-right');assert.equal(scene.kind,'gauges');
});
test('a saved scene can own the whole shelf, a half, and the center (issue #101)',()=>{
 const external=[{id:'health',source:'glass',kind:'gauges',label:'Glass health',gauges:[{label:'CPU',value:30,text:'30%'}],size:'small',expires_ms:now+100000},
   {id:'debug',source:'glass',kind:'list',label:'Debug',items:[{text:'asr',value:'ok'}],size:'small',expires_ms:now+100000}];
 const whole=new Scheduler().select(candidates(state({sceneWidgets:{'sender/glass/health':'shelf','sender/glass/debug':'center'},external}),now),now);
 const w=whole.find(x=>x.id==='sender/glass/health'),d=whole.find(x=>x.id==='sender/glass/debug');
 assert.equal(w.slot,'shelf');assert.equal(w.size,'wide');
 assert.equal(d.slot,'center');assert.equal(d.size,'large');
 // named halves keep their side
 const halves=new Scheduler().select(candidates(state({sceneWidgets:{'sender/glass/health':'shelf-left','sender/glass/debug':'shelf-right'},external}),now),now);
 assert.deepEqual(halves.filter(x=>x.id.startsWith('sender/glass/')).map(x=>[x.id.split('/')[2],x.slot,x.size]),
   [['health','shelf-left','medium'],['debug','shelf-right','medium']]);
 // the center kind's own form is its corner fallback, never a lie: a stat put in the center spreads on the shelf instead
 const stat=new Scheduler().select(candidates(state({sceneWidgets:{'sender/test/plain':'center'},external:[{id:'plain',source:'test',kind:'stat',value:'3',label:'Plain',expires_ms:now+100000}]}),now));
 assert.equal(stat.find(x=>x.id==='sender/test/plain').slot,'shelf');
});
test('music in the center keeps a pinned shelf widget; the rest fold',()=>{
 const external=[{id:'headlines',source:'news',kind:'story',label:'NPR',headline:'A story',size:'large',expires_ms:now+100000},
   {id:'deploys',source:'ci',kind:'list',label:'Deploys',items:[{text:'api',value:'ok'}],expires_ms:now+100000}];
 const music=candidates(state({scene:'now_playing',external,preferences:{'sender/news/headlines':{pinned:true}}}),now);
 assert.equal(music.find(w=>w.id==='sender/news/headlines').size,'wide');
 assert.equal(music.find(w=>w.id==='sender/ci/deploys').size,'small');
 const unpinned=candidates(state({scene:'now_playing',external}),now);
 assert.equal(unpinned.find(w=>w.id==='sender/news/headlines').size,'small');
});
test('the shelf stays through a conversation; a full scene folds it into small forms',()=>{
 const sky={hours:[{label:'1 PM',temp:58,icon:'cloud'}]};
 const external=[{id:'deploys',source:'ci',kind:'list',label:'Deploys',items:[{text:'api',value:'ok'},{text:'web',value:'running'}],expires_ms:now+100000},
   {id:'build',source:'ci',kind:'progress',label:'Build',percent:62.4,expires_ms:now+100000}];
 const resting=candidates(state({sky,external}),now);
 assert.equal(resting.find(w=>w.id==='sender/ci/deploys').kind,'list');
 assert.equal(resting.find(w=>w.id==='sender/ci/deploys').size,'medium');
 assert.equal(resting.find(w=>w.id==='sender/ci/build').kind,'stat');     // progress is small by default
 assert.equal(resting.find(w=>w.id==='sender/ci/build').data.value,'62%');
 for (const scene of ['listen','think','speak']){
   const talking=candidates(state({scene,sky,external}),now);
   assert.equal(talking.find(w=>w.id==='sender/ci/deploys').size,'medium',scene);
   assert(talking.some(w=>w.id==='local/forecast'),scene);
 }
 const busy=candidates(state({scene:'weather',sky,external}),now);
 assert(!busy.some(w=>w.id==='local/forecast'));
 // the week board has the days across the glass; the shelf would only repeat it
 const board=candidates(state({scene:'weather_week',sky,external}),now);
 assert(!board.some(w=>w.id==='local/forecast'));
 assert(board.some(w=>w.id==='sender/ci/deploys'));
 const deploys=busy.find(w=>w.id==='sender/ci/deploys');
 assert.equal(deploys.kind,'message');assert.equal(deploys.size,'small');
 assert.equal(deploys.data.caption,deploys.data.headline==='ok' ? 'API · 1/2' : 'WEB · 2/2');
});
test('several timers become one list; one stays a corner widget',()=>{
 const timers=[{label:'Pasta',ends_ms:now+90000},{label:'Tea',ends_ms:now+300000}];
 const both=candidates(state({timers}),now).find(w=>w.id==='local/timer');
 assert.equal(both.kind,'list');assert.deepEqual(both.data.items.map(i=>i.text),['Pasta','Tea']);
 const folded=candidates(state({scene:'weather',timers}),now).find(w=>w.id==='local/timer');
 assert.equal(folded.kind,'countdown');assert.equal(folded.data.more,1);
 assert.equal(candidates(state({timers:timers.slice(0,1)}),now)[0].kind,'countdown');
 // while the soonest one is full screen, the next waits in a corner
 const onStage=candidates(state({scene:'timer',timers}),now).find(w=>w.id==='local/timer');
 assert.equal(onStage.kind,'countdown');assert.equal(onStage.data.label,'Tea');
 assert.equal(candidates(state({scene:'timer',timers:timers.slice(0,1)}),now).length,0);

});
test('household size preferences override, and the agenda lists what is left of today',()=>{
 const sky={hours:[{label:'1 PM',temp:58,icon:'cloud'}]};
 const medium=candidates(state({sky,preferences:{'local/forecast':{size:'medium'}}}),now)[0];
 assert.equal(medium.size,'medium');
 // small: what it's like out now, as a corner stat
 const small=candidates(state({sky,preferences:{'local/forecast':{size:'small'}}}),now);
 assert.equal(small.length,1);assert.equal(small[0].kind,'stat');assert.equal(small[0].data.value,'58°');
 const agenda=[{title:'Standup',start_ms:now+20*60000,end_ms:now+35*60000},{title:'Done already',start_ms:now-7200000,end_ms:now-3600000},
   {title:'Lunch',start_ms:now+3*3600000,end_ms:now+4*3600000},{title:'Holiday',start_ms:now-1000,end_ms:now+86400000,all_day:true}];
 const today=candidates(state({agenda}),now)[0];
 assert.equal(today.id,'local/agenda');assert.equal(today.kind,'list');
 assert.deepEqual(today.data.items.map(i=>i.text),['Holiday','Standup','Lunch']);
 assert.equal(today.data.items[0].value,'All day');
 assert.equal(candidates(state({agenda:[{title:'Soon',start_ms:now+5*60000,end_ms:now+3600000}]}),now)[0].tier,'activity');
});
test('the catalog never shows tomorrow\'s high as today\'s weather',()=>{
 const card=s=>require('../widget-system.js').catalog(state({catalog:builtinCatalog,weather:{when:'tomorrow',temp:71,label:'Sunny'},...s}),now).find(w=>w.id==='local/weather');
 const live=card({sky:{temp:39.4,label:'overcast',icon:'cloud'}});
 assert.equal(live.preview,'39°');assert.equal(live.detail,'Overcast');
 assert(card({sky:null}).example,'no current reading: an example, not tomorrow');
});
test('the agenda reaches into the days ahead once glassd numbers them',()=>{
 const agenda=[{title:'Standup',start_ms:now+20*60000,end_ms:now+35*60000,day:0},
   {title:'Dentist',start_ms:now+26*3600000,end_ms:now+27*3600000,day:1,weekday:'Tue'},
   {title:'Trip',start_ms:now+3*86400000,end_ms:now+4*86400000,all_day:true,day:3,weekday:'Fri'}];
 const ahead=candidates(state({agenda}),now)[0];
 assert.equal(ahead.id,'local/agenda');assert.equal(ahead.kind,'list');
 assert.equal(ahead.data.label,'Up next','the list past today is not called Today');
 assert.deepEqual(ahead.data.items.map(i=>i.text),['Standup','Dentist','Trip']);
 assert.match(ahead.data.items[0].value,/^\d{1,2}:\d{2} (AM|PM)$/,'today is still just a time');
 // short weekday, not "Tomorrow": the half-shelf's value column ellipsizes the long word
 assert.match(ahead.data.items[1].value,/^Tue \d{1,2}:\d{2} (AM|PM)$/,'tomorrow carries its weekday');
 assert.equal(ahead.data.items[2].value,'Fri','further days carry it too');
 // today's events done: tomorrow alone keeps the widget standing; an old payload with no
 // weekday falls back to the long word
 const later=candidates(state({agenda:[{title:'Tomorrow only',start_ms:now+30*3600000,end_ms:now+31*3600000,day:1}]}),now)[0];
 assert.equal(later.id,'local/agenda');assert.equal(later.data.label,'Up next');
 assert.match(later.data.items[0].value,/^Tomorrow \d{1,2}:\d{2} (AM|PM)$/);
 // a scene form shows what's on today before anything tomorrow
 const scene=candidates(state({sceneWidgets:{'local/agenda':'bottom-right'},agenda:[
   {title:'Tonight',start_ms:now+3600000,end_ms:now+7200000,day:0},
   {title:'Tomorrow thing',start_ms:now+26*3600000,end_ms:now+27*3600000,day:1,weekday:'Tue'}]}),now)
   .find(w=>w.id==='local/agenda');
 assert.equal(scene.kind,'message');assert.equal(scene.data.headline,'Tonight');
});
test('every sender kind has a small form',()=>{
 const forms={list:{label:'L',items:[{text:'a'}]},checklist:{label:'C',items:[{text:'a',ok:true},{text:'b',ok:false}]},
   progress:{label:'P',percent:40},trend:{label:'T',points:[1,2,3.25],unit:'°'},meter:{label:'M',value:7,unit:'%'},now_playing:{title:'Song',artist:'Band'}};
 const small=Object.fromEntries(Object.entries(forms).map(([k,d])=>[k,smallForm(k,d)]));
 assert.equal(small.checklist.data.headline,'b');assert.equal(small.checklist.data.caption,'C · 1/2 DONE');assert.equal(small.trend.data.value,'3.3°');
 assert.equal(small.meter.data.value,'7%');assert.equal(small.now_playing.data.headline,'Song');
 assert(Object.values(small).every(f=>f && ['stat','message'].includes(f.kind)));
 assert.equal(smallForm('forecast',{hours:[]}),null);
});

test('small forms keep the widget icon',()=>{
 const {smallForm}=require('../widget-system.js');
 assert.equal(smallForm('list',{label:'AI server',icon:'cpu',items:[{text:'GPU',value:'95%'}]}).data.icon,'cpu');
 assert.equal(smallForm('stat',{label:'Inside',value:'66°',icon:'thermometer-half'}).data.icon,'thermometer-half');
 assert.equal(smallForm('stat',{label:'Inside',value:'66°'}).data.icon,undefined);
});

test('a list in a corner shows one row at a time, by the clock',()=>{
 const {smallForm,ROW_MS}=require('../widget-system.js');
 const d={label:'AI server',items:[{text:'Speed',value:'47 tok/s'},{text:'GPU',value:'95%'},{text:'Today',value:'1.4k tokens'}]};
 const at=t=>smallForm('list',d,t).data;
 assert.equal(at(0).headline,'47 tok/s');assert.equal(at(0).caption,'SPEED · 1/3');
 assert.equal(at(ROW_MS).headline,'95%');assert.equal(at(ROW_MS*2+1).caption,'TODAY · 3/3');
 assert.equal(at(ROW_MS*3).headline,'47 tok/s');
 // rows without a value keep the list's name
 assert.deepEqual(smallForm('list',{label:'Today',items:[{text:'Mow the lawns'},{text:'Call the vet'}]},0).data,
   {headline:'Mow the lawns',caption:'TODAY · 1/2',source:'',state:'idle'});
 assert.equal(smallForm('list',{label:'One',items:[{text:'a'}]},ROW_MS).data.caption,'ONE');
 // a to-do wraps to the corner's second line; one longer than that stays on the shelf
 assert.equal(smallForm('list',{label:'Today',items:[{text:'Fix the faucet on the back porch'}]},0).data.headline,'Fix the faucet on the back porch');
 // a long row is never a bare count: its words lead (wrapped), its value under them
 assert.deepEqual(smallForm('list',{label:'Today',items:[{text:'Call the plumber about the faucet on the back porch'}]},0).data,
   {headline:'Call the plumber about the faucet on the back porch',caption:'TODAY',source:'',state:'idle'});
 // what's running comes round first, then the rest in order
 const hermes={label:'Hermes',mark:'hermes',items:[{text:'Glass review',value:'Done · 6m',state:'ok'},{text:'Patrick\'s note on scenes: when we are working',value:'Working · 5m',state:'running'}]};
 assert.deepEqual(smallForm('list',hermes,0).data,{headline:'Patrick\'s note on scenes: when we are working',caption:'WORKING · 5M · 1/2',source:'hermes',state:'running'});
 assert.equal(smallForm('list',hermes,ROW_MS).data.headline,'Glass review');
 // a board row brings a name, a number and a title, and a corner holds two of those: the number
 // over the name, since a title is the one thing a corner was never going to fit
 const board={label:'Agent work',items:[{text:'Rename image sorting tools',kicker:'solcast · mac',value:'2.2M',state:'running'}]};
 assert.deepEqual(smallForm('list',board,0).data,
   {headline:'2.2M',caption:'SOLCAST · MAC',source:'',state:'running'});
 // with no number its words lead, and the name says whose they are
 assert.deepEqual(smallForm('list',{label:'Agent work',items:[{text:'Back up memories',kicker:'hermes'}]},0).data,
   {headline:'Back up memories',caption:'HERMES',source:'',state:'idle'});
});
test('a long note asks for the whole shelf; the notes view has the screen to itself',()=>{
 const short=candidates(state({notes:[{id:1,from:'h',level:'notice',title:'Door',body:'Front.'}]}),now).find(w=>w.id==='local/notes');
 assert.equal(short.size,'medium');
 const long=candidates(state({notes:[{id:1,from:'h',level:'notice',title:'Overnight report',body:'x '.repeat(80)}]}),now).find(w=>w.id==='local/notes');
 assert.equal(long.size,'wide');
 const viewing=candidates(state({scene:'notes',notes:[{id:1,from:'h',level:'urgent',title:'Door'}],external:[external('a')]}),now);
 assert.deepEqual(viewing,[]);
});
test('shelf overflow waits in a free corner, never displacing a corner widget',()=>{
 const s=new Scheduler();
 const list=candidates(state({sky:{hours:[{label:'1 PM',temp:50,icon:'sun'}]},external:[
   external('temps'),external('ai',{kind:'list',label:'AI',items:[{text:'Speed',value:'37 tok/s'}]}),
   external('hot',{kind:'list',label:'Hot',items:[{text:'axon',value:'1'}]})]}),now);
 const shown=s.select(list,now);
 const corner=shown.filter(w=>SLOTS.includes(w.slot));
 assert(ids(corner).includes('sender/test/temps'));
 // the forecast has the shelf; both lists wait in corners as their small forms
 assert(ids(shown).includes('local/forecast'));
 assert(ids(corner).includes('sender/test/ai') && ids(corner).includes('sender/test/hot'));
 assert.equal(corner.find(w=>w.id==='sender/test/ai').kind,'message');
});
test('the outside temperature shows once: the forecast leads with now, no second weather corner',()=>{
 const sky={temp:39,label:'overcast',icon:'cloud',hours:[{label:'7 AM',temp:38,icon:'cloud'}]};
 const list=candidates(state({sky,weather:{temp:39,label:'Overcast',icon:'cloud'},weatherUntil:now+50000}),now);
 assert(!list.some(w=>w.id==='local/weather'));
 const forecast=list.find(w=>w.id==='local/forecast');
 assert.deepEqual(forecast.data.hours[0],{label:'Now',temp:39,icon:'cloud'});
 // folded into a corner during a full scene: "39°, overcast"
 const folded=candidates(state({scene:'clock',sky}),now).find(w=>w.id==='local/forecast');
 assert.equal(folded.kind,'stat');assert.equal(folded.data.value,'39°');assert.equal(folded.data.label,'Overcast');
});
test('with the week aboard, the board is seven days and the today corner keeps its place',()=>{
 const sky={temp:39,label:'overcast',icon:'cloud',hours:[{label:'7 AM',temp:38,icon:'cloud'}],
  week:[{day:'Today',hi:45,icon:'partly'},{day:'Tomorrow',date:'2026-12-07',hi:38,icon:'rain'},
        {day:'Tue',hi:41,icon:'sun'},{day:'Wed',hi:44,icon:'sun'},{day:'Thu',hi:39,icon:'cloud'},
        {day:'Fri',hi:36,icon:'snow'},{day:'Sat',hi:42,icon:'partly'},{day:'Sun',hi:47,icon:'sun'}]};
 const list=candidates(state({sky,weather:{temp:39,label:'Overcast',icon:'cloud'},weatherUntil:now+50000}),now);
 const forecast=list.find(w=>w.id==='local/forecast');
 assert.equal(forecast.data.label,'7-Day');
 // column two says its weekday: every label fits a ~70 px column in the detail role
 assert.deepEqual(forecast.data.hours.map(h=>h.label),['Today','Mon','Tue','Wed','Thu','Fri','Sat']);
 assert.equal(forecast.data.hours[0].temp,45);
 // a row with no date still fits, as the spoken-short Tmrw
 const undated={...sky,week:sky.week.map(d=>({...d,date:undefined}))};
 assert.equal(candidates(state({sky:undated}),now).find(w=>w.id==='local/forecast').data.hours[1].label,'Tmrw');
 // the shelf fits all seven: the page's forecastCols divides the 488 px shelf by 69
 assert(require('fs').readFileSync(__dirname+'/../page/widgets.js','utf8').includes('b.w / 69'));
 // a days board does not claim the Now slot, so the today corner is not suppressed
 assert(list.some(w=>w.id==='local/weather'));
 // A corner still shows all seven daily highs, and today's conditions can sit next to it.
 const folded=candidates(state({scene:'clock',sky}),now).find(w=>w.id==='local/forecast');
 assert.equal(folded.kind,'forecast_compact');
 assert.deepEqual(folded.data.days,forecast.data.hours);
 const shown=new Scheduler().select(candidates(state({scene:'clock',sky,weather:{temp:39,label:'Overcast',icon:'cloud'},weatherUntil:now+50000}),now),now);
 assert.equal(shown.find(w=>w.id==='local/weather').data.value,'39°');
 assert.equal(shown.find(w=>w.id==='local/forecast').kind,'forecast_compact');
 // Explicit placement works in a saved scene even if the hourly payload is missing.
 const preset=new Scheduler().select(candidates(state({sky:{week:sky.week},sceneWidgets:{'local/forecast':'bottom-right'}}),now),now);
 assert.equal(preset[0].slot,'bottom-right');
 assert.deepEqual(preset[0].data.days,forecast.data.hours);
 const preview=require('../widget-system.js').catalog(state({catalog:builtinCatalog,sky:{week:sky.week}}),now).find(w=>w.id==='local/forecast');
 assert.equal(preview.preview,'45°');
 assert.equal(preview.example,false);
 // tomorrow's answer never wears today's name in the corner: the sky's current reading rides in
 const tmr=candidates(state({sky,weather:{temp:51,label:'Rain likely',icon:'rain',when:'tomorrow'},weatherUntil:now+50000}),now).find(w=>w.id==='local/weather');
 assert.equal(tmr.data.value,'39°');assert.equal(tmr.data.label,'Overcast');
});
test('a folded checklist names what is next, however long; all done it counts',()=>{
 const all=smallForm('checklist',{label:'Doors',items:[{text:'Front',ok:true},{text:'Back',ok:true}]});
 assert.equal(all.kind,'stat');assert.equal(all.data.value,'2/2');
 const long=smallForm('checklist',{label:'Backlog',items:[{text:'The Legend of Zelda: Tears of the Kingdom',ok:false}]});
 assert.equal(long.kind,'message');assert.equal(long.data.headline,'The Legend of Zelda: Tears of the Kingdom');assert.equal(long.data.caption,'BACKLOG · 0/1 DONE');
});
test('a pinned weather corner shows even with the forecast up',()=>{
 const sky={temp:39,label:'overcast',icon:'cloud',hours:[{label:'7 AM',temp:38,icon:'cloud'}]};
 const list=candidates(state({sky,weather:{temp:51,label:'Mostly clear',icon:'sun'},preferences:{'local/weather':{pinned:true,slot:'bottom-left'}}}),now);
 const w=list.find(x=>x.id==='local/weather');
 assert(w);assert.equal(w.data.value,'51°');assert.equal(w.preferred,'bottom-left');
});
test('long lists show five rows in place; the full-screen view has the screen to itself',()=>{
 const items=Array.from({length:9},(_,i)=>({text:'row '+i,value:String(i),state:'running'}));
 const w=candidates(state({external:[external('ai',{kind:'list',label:'AI',items})]}),now).find(x=>x.id==='sender/test/ai');
 assert.equal(w.data.items.length,5);assert.equal(w.data.more,4);
 // plain rows (headlines) all come through: the shelf pages them
 const plain=Array.from({length:9},(_,i)=>({text:'story '+i,value:'HN'}));
 assert.equal(candidates(state({external:[external('news',{kind:'list',label:'Headlines',items:plain})]}),now).find(x=>x.id==='sender/test/news').data.items.length,9);
 assert.deepEqual(candidates(state({scene:'widget',external:[external('ai',{kind:'list',label:'AI',items})]}),now),[]);
});
test('a stat with a picture becomes a corner message with its cover',()=>{
 const w=candidates(state({external:[external('playing',{kind:'stat',value:'3.2 h',label:'Cairn',art:'/art/0123456789abcdef.jpg'})]}),now).find(x=>x.id==='sender/test/playing');
 assert.equal(w.kind,'message');assert.equal(w.size,'small');
 assert.equal(w.data.headline,'Cairn');assert.equal(w.data.caption,'3.2 H');assert.equal(w.data.art,'/art/0123456789abcdef.jpg');
});
test('the video in the page is a widget: the shelf while resting, a corner otherwise, where it is put',()=>{
 const video = {aspect:2.4};
 const find = list => list.find(w=>w.id==='local/video');
 // resting: large across the shelf, pinned while it plays
 const resting = find(candidates(state({video}),now));
 assert.equal(resting.kind,'video');assert.equal(resting.size,'wide');assert(resting.pinned);
 assert.equal(resting.data.aspect,2.4);
 // a full scene has the lower screen: it folds into a corner as itself
 const folded = find(candidates(state({scene:'weather',video}),now));
 assert.equal(folded.size,'small');assert.equal(folded.kind,'video');
 // full screen is its own scene: no widget copy then; nothing when no video plays
 assert(!find(candidates(state({scene:'video',video}),now)));
 assert(!find(candidates(state({}),now)));
 // the household's corner and size hold
 const placed = find(candidates(state({video,preferences:{'local/video':{pinned:true,slot:'top-right',size:'small'}}}),now));
 assert.equal(placed.size,'small');assert.equal(placed.preferred,'top-right');assert(placed.placed);
 const s = new Scheduler();
 assert.equal(s.select([placed],now)[0].slot,'top-right');
 // medium: half the shelf
 const half = s.select([find(candidates(state({video,preferences:{'local/video':{size:'medium'}}}),now))],now)[0];
 assert(half.slot.startsWith('shelf-'));
});

test('the layout labels both shelf halves and includes empty corners',()=>{
 const {layoutSlots} = require('../widget-system.js');
 const map = layoutSlots([
   {id:'local/weather',slot:'top-left',data:{label:'Weather'}},
   {id:'sender/news/headlines',slot:'shelf',data:{label:'Headlines'}},
 ]);
 assert.equal(map.length,7);
 assert.equal(map.find(x=>x.slot==='top-left').label,'Weather');
 assert.equal(map.find(x=>x.slot==='bottom-right').label,'');
 assert.deepEqual(map.filter(x=>x.shared).map(x=>x.label),['Headlines','Headlines']);
});

test('a named corner rotates only available members and yields to an explicit placement',()=>{
 const scheduler = new Scheduler();
 const a=external('one'), b=external('two'), c=external('other');
 const ids=['sender/test/one','sender/test/two'];
 const rule=[{slot:'bottom-left',widgets:ids,seconds:5}];
 const shown = (external,at,preferences={}) => scheduler.select(candidates(state({external,preferences}),at),at,rule);
 assert.equal(shown([a,b,c],now).find(w=>w.slot==='bottom-left').id,ids[0]);
 assert.equal(shown([a,b,c],now+4999).find(w=>w.slot==='bottom-left').id,ids[0]);
 assert.equal(shown([a,b,c],now+5000).find(w=>w.slot==='bottom-left').id,ids[1]);
 assert.equal(shown([a,b,c],now+6000,{[ids[1]]:{hidden:true}}).find(w=>w.slot==='bottom-left').id,ids[0]);
 assert.equal(shown([a,b,c],now+7000,{'sender/test/other':{pinned:true,slot:'bottom-left'}}).find(w=>w.slot==='bottom-left').id,'sender/test/other');
});

test('his pins can share a corner: a rotation takes turns among pinned members (2026-12-03)',()=>{
 const scheduler = new Scheduler();
 const a=external('dinners'), b=external('christmas'), c=external('other');
 const ids=['sender/test/dinners','sender/test/christmas'];
 const rule=[{slot:'top-left',widgets:ids,seconds:30}];
 const pins={[ids[0]]:{pinned:true,slot:'top-left'},[ids[1]]:{pinned:true,slot:'top-left'}};
 const shown = at => scheduler.select(candidates(state({external:[a,b,c],preferences:pins}),at),at,rule);
 assert.equal(shown(now).find(w=>w.slot==='top-left').id,ids[0]);
 assert.equal(shown(now+30000).find(w=>w.slot==='top-left').id,ids[1]);
 // the member waiting its turn isn't also drawn in another corner
 assert.equal(shown(now+30001).filter(w=>ids.includes(w.id)).length,1);
});

test('a saved scene gets the first timed appointment and preserves urgent notes',()=>{
 const inputs=state({
   sceneWidgets:{'local/agenda':'bottom-right'},
   agenda:[
     {title:'All day reminder',all_day:true,start_ms:now-1000,end_ms:now+3600000},
     {title:'First appointment',start_ms:now+60000,end_ms:now+120000},
   ],
   notes:[{id:'urgent',from:'mirror',title:'Urgent',body:'Attention',level:'urgent'}],
   external:[external('unselected')],
 });
 const list = new Scheduler().select(candidates(inputs,now),now);
 assert.equal(list.find(w=>w.id==='local/agenda').data.headline,'First appointment');
 assert.equal(list.find(w=>w.id==='local/agenda').slot,'bottom-right');
 assert.ok(list.some(w=>w.id==='local/notes'));
 assert.ok(!list.some(w=>w.id==='sender/test/unselected'));
});

test('the newest pin gets the shelf, and an older wide pin shrinks to share it (2026-12-03)',()=>{
 const now=1000000;
 const forecast={id:'local/forecast',kind:'list',tier:'activity',pinned:true,userPinned:true,pinnedAt:100,size:'wide',priority:0,data:{label:'Forecast',items:[{text:'Mon'}]}};
 const hermes={id:'sender/glass/hermes',kind:'list',tier:'activity',pinned:true,userPinned:true,pinnedAt:200,size:'medium',priority:0,data:{label:'Hermes',items:[{text:'Glass review',value:'6:30 PM'}]}};
 const shown=new Scheduler().select([forecast,hermes],now);
 assert.deepEqual(shown.map(w=>[w.id,w.size]).sort(),[['local/forecast','medium'],['sender/glass/hermes','medium']]);
});

test('a long list the shelf has no room for shows its rows in a corner; what is left out says why',()=>{
 const now=1000000;
 const big=(id,at)=>({id,kind:'list',tier:'activity',pinned:true,userPinned:true,pinnedAt:at,size:'medium',priority:0,preferred:'bottom-right',data:{label:id.split('/')[1],items:[{text:'a very long row that will not fit a corner whole',state:'running'}]}});
 const corner=id=>({id,kind:'stat',tier:'ambient',pinned:false,size:'small',priority:0,preferred:'top-left',data:{value:'1',label:id}});
 const s=new Scheduler();
 const out=s.select([big('local/a',300),big('local/b',200),big('local/c',100),corner('local/w'),corner('local/x'),corner('local/y'),corner('local/z')],now);
 const c=out.find(w=>w.id==='local/c');
 assert.deepEqual([c.size,c.kind,c.data.headline],['small','message','a very long row that will not fit a corner whole']);
 assert.equal(s.reasons.get('local/c'),'no room on the shelf: a (medium, pinned), b (medium, pinned) take it');
 const left=['local/w','local/x','local/y','local/z'].filter(id=>!out.some(w=>w.id===id));
 assert.equal(left.length,1);
 assert.match(s.reasons.get(left[0]),/^no free corner: /);
});
test('the debug widget: off until asked for, then on the shelf through the turn it shows',()=>{
 const items=[{text:'heard: show the music art',value:'13:42:07',state:'running'},
   {text:'configure_widget action=show target=music → Enabled the music widget.',value:'0.1s',state:'ok'},
   {text:'show_look scene=now_playing',state:'running'}];
 const external=[{id:'debug',source:'glass',kind:'list',label:'Debug',items,size:'large',priority:10,icon:'bug',expires_ms:now+100000}];
 assert.deepEqual(candidates(state({external,preferences:{'sender/glass/debug':{hidden:true}}}),now),[]);
 for (const scene of ['ambient','think','speak']){
   const shown=new Scheduler().select(candidates(state({scene,external,preferences:{'sender/glass/debug':{pinned:true}}}),now),now);
   assert.deepEqual(shown.map(w=>[w.id,w.slot,w.size]),[['sender/glass/debug','shelf','wide']],scene);
   assert.deepEqual(shown[0].data.items.map(i=>i.state),['running','ok','running']);
 }
 // dense: every row goes to the shelf, which fits what it can in small type (a plain status list keeps five)
 const many=Array.from({length:12},(_,k)=>({text:`row ${k}`,state:'ok'}));
 const rows=dense=>candidates(state({external:[{...external[0],items:many,dense}],preferences:{'sender/glass/debug':{pinned:true}}}),now)[0].data;
 assert.equal(rows(true).items.length,12);
 assert.equal(rows(false).items.length,5);assert.equal(rows(false).more,7);
});
test('the video he puts in the center plays there',()=>{
 const placed=new Scheduler().select(candidates(state({video:{aspect:16/9},preferences:{'local/video':{pinned:true,size:'large'}}}),now),now)
   .find(w=>w.id==='local/video');
 assert.equal(placed.slot,'center');assert.equal(placed.size,'large');assert.equal(placed.kind,'video');
});
test('the center: his large pin goes there, the newest ask wins it, and senders can\'t claim it',()=>{
 const list=(id,label)=>({id,source:'test',kind:'list',label,items:[{text:'a'}],expires_ms:now+100000});
 const external=[list('dinners','Dinners'),list('backlog','Backlog'),{...list('news','News'),size:'large'}];
 const pick=prefs=>new Scheduler().select(candidates(state({external,preferences:prefs}),now),now).map(w=>[w.id.split('/').pop(),w.slot,w.size]);
 // pinned large: the center; a sender's own large is the whole shelf
 assert.deepEqual(pick({'sender/test/dinners':{pinned:true,size:'large'}}).filter(w=>w[0]!=='backlog'),
   [['dinners','center','large'],['news','shelf','wide']]);
 // two for the center: the newest ask gets it, the other waits in a corner
 const two=pick({'sender/test/dinners':{pinned:true,size:'large',at_ms:1},'sender/test/backlog':{pinned:true,size:'large',at_ms:2}});
 assert.deepEqual(two.find(w=>w[1]==='center'),['backlog','center','large']);
 assert.equal(two.find(w=>w[0]==='dinners')[2],'small');
 // a large that isn't his pin, or a kind with nothing to fill it, is the whole shelf instead
 assert.equal(candidates(state({external,preferences:{'sender/test/dinners':{pinned:false,size:'large'}}}),now).find(w=>w.id==='sender/test/dinners').size,'wide');
 const stat=candidates(state({external:[{id:'t',source:'test',kind:'stat',value:'1',label:'T',expires_ms:now+100000}],
   preferences:{'sender/test/t':{pinned:true,size:'large'}}}),now)[0];
 assert.notEqual(stat.size,'large');
 // outside the resting screen it folds to its corner form like any shelf widget
 const busy=candidates(state({scene:'weather',external,preferences:{'sender/test/dinners':{pinned:true,size:'large'}}}),now).find(w=>w.id==='sender/test/dinners');
 assert.equal(busy.size,'small');
});
test('the left and right shelf he names hold, even for a lone list',()=>{
 const list=id=>({id,source:'test',kind:'list',label:id,items:[{text:'a'}],expires_ms:now+100000});
 const pick=(external,prefs)=>new Scheduler().select(candidates(state({external,preferences:prefs}),now),now).map(w=>[w.id.split('/').pop(),w.slot,w.size]);
 assert.deepEqual(pick([list('todo')],{'sender/test/todo':{pinned:true,slot:'shelf-right'}}),[['todo','shelf-right','medium']]);
 assert.deepEqual(pick([list('todo'),list('dinners')],{'sender/test/todo':{pinned:true,slot:'shelf-right'},'sender/test/dinners':{pinned:true,slot:'shelf-left'}}).sort(),
   [['dinners','shelf-left','medium'],['todo','shelf-right','medium']]);
});
test('the holiday look survives the glass going off: nothing lays it out again on waking (2026-12-06)',()=>{
 const off=pageSource().match(/name === 'off'\)\{([\s\S]*?)\n  \} else if/)[1].replace(/\/\/.*/g,'');
 const HOLI_START=40,HOLI_N=12,N=100,cleared=new Set();
 new Function('away','HOLI_START','HOLI_N','N',off)((a,b)=>{for(let i=a;i<b;i++)cleared.add(i);},HOLI_START,HOLI_N,N);
 for(let i=0;i<N;i++) assert.equal(cleared.has(i),i<HOLI_START||i>=HOLI_START+HOLI_N);
});

test('A gallery shows one of its pictures at a time, by the clock, whole on the shelf and alone in a corner', ()=>{
 const {galleryAt} = require('../widget-system.js');
 const pictures = [{art:'/uploads/hermes/a-0001.jpg?a=1.50',caption:'Lake Dillon'},{art:'/uploads/hermes/b-0002.jpg?a=0.75'}];
 const g = {kind:'gallery',label:'Photos',seconds:20,pictures};
 assert.equal(galleryAt(g, 0).k, 0);
 assert.equal(galleryAt(g, 20000).k, 1);
 assert.equal(galleryAt(g, 40000).k, 0);
 assert.equal(galleryAt({...g, seconds:1}, 8000).k, 1);   // never faster than every 8 s
 assert.equal(galleryAt({...g, pictures:[]}, 0), null);
 const list = candidates(state({external:[external('photos',{...g,size:undefined,value:undefined})]}), 20000);
 const w = list.find(w => w.id === 'sender/test/photos');
 assert.equal(w.size, 'wide');
 assert.equal(w.data.art, pictures[1].art);
 const small = smallForm('gallery', w.data);
 assert.equal(small.kind, 'message');
 assert.equal(small.data.art, pictures[1].art);
 assert.equal(small.data.caption, 'PHOTOS · 2/2');
});

test('A note with a picture takes the whole shelf and carries its picture', ()=>{
 const list = candidates(state({notes:[{id:1,from:'claude',level:'info',title:'Settings page is live',art:'/uploads/claude/shot-00aa.jpg?a=1.78'}]}), now);
 const n = list.find(w => w.id === 'local/notes');
 assert.equal(n.size, 'wide');
 assert.equal(n.data.art, '/uploads/claude/shot-00aa.jpg?a=1.78');
});

test('the rotation view sweeps live widgets in order and ends when none are left',()=>{
 const html=pageSource();
 const src=html.slice(html.indexOf('const BIG_ROT_S'),html.indexOf('// ---------- notes: every note'))
   .replace(/\/\*[\s\S]*?\*\/|\/\/.*/g,'')
   .replace(/\bexternalWidgets\b/g,'EXT').replace(/\bagendaLive\b/g,'AG').replace(/\bwidgetPreferences\b/g,'WP');
 const scope={EXT:[],AG:[],WP:{}};
 const {bigRotateIds,bigRotateNext}=new Function('s',
   'with(s){'+src+'; return {bigRotateIds,bigRotateNext};}')(scope);
 const live=(source,id,exp)=>({source,id,expires_ms:exp});
 const now=1000000;
 // stable order: sender widgets sorted by id, the calendar last when something is ahead;
 // widgets he hid stay hidden, and the axon activity feed is never a rotation target
 scope.EXT=[live('z','ai',now+60000),live('a','bot',now+60000),live('g','gone',now-1),live('axon','activity',now+60000)];
 scope.AG=[{title:'Now',end_ms:now-1}];
 assert.deepEqual(bigRotateIds(now),['sender/a/bot','sender/z/ai']);
 scope.WP={'sender/a/bot':{hidden:true},'local/agenda':{hidden:true}};
 assert.deepEqual(bigRotateIds(now),['sender/z/ai']);
 scope.WP={};
 scope.AG=[{title:'Next',start_ms:now+60000}];
 assert.deepEqual(bigRotateIds(now),['sender/a/bot','sender/z/ai','local/agenda']);
 // the sweep: 8 s each, wraps, an expired widget yields the place right after it, empty = null
 scope.AG=[]; const ids=bigRotateIds(now);
 let s=bigRotateNext(ids,{id:null,i:-1,at:0},now);
 assert.equal(s.id,'sender/a/bot');
 s=bigRotateNext(ids,s,now+7000); assert.equal(s.id,'sender/a/bot');
 s=bigRotateNext(ids,s,now+8000); assert.equal(s.id,'sender/z/ai');
 s=bigRotateNext(ids,s,now+16000); assert.equal(s.id,'sender/a/bot');
 s=bigRotateNext(ids.filter(i=>i!=='sender/a/bot'),s,now+16500); assert.equal(s.id,'sender/z/ai');
 assert.deepEqual(bigRotateNext([],s,now+17000),{id:null,i:-1,at:now+17000});
 // expiry mid-sweep hands the freed place to the next widget (three-widget sweep, review on #51)
 scope.EXT=[live('z','ai',now+60000),live('a','bot',now+60000),live('m','mid',now+60000)];
 const three=bigRotateIds(now);
 assert.deepEqual(three,['sender/a/bot','sender/m/mid','sender/z/ai']);
 s=bigRotateNext(three,{id:null,i:-1,at:0},now); assert.equal(s.id,'sender/a/bot');
 s=bigRotateNext(three,s,now+8000); assert.equal(s.id,'sender/m/mid');
 s=bigRotateNext(three.filter(i=>i!=='sender/m/mid'),s,now+9000); assert.equal(s.id,'sender/z/ai');
});
