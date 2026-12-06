const {test}=require('node:test'),assert=require('node:assert/strict');
const {Stage}=require('../display-stage.js');
test('the widget list survives every voice transition and its old short hold',()=>{
 const stage=new Stage();stage.show({scene:'widget_catalog',hold:2},0);
 for(const state of ['listen','think','speak','listen','ambient']){
  stage.setState(state);assert.equal(stage.scene(60000,state),'widget_catalog');
  assert.equal(stage.dock,['listen','think','speak'].includes(state));
 }
});
test('new content replaces old; dismissal and off release the stage',()=>{
 const s=new Stage();s.show({scene:'widget_catalog'},0);s.show({scene:'agents'},1);assert.equal(s.scene(1,'listen'),'widget_catalog');s.show({scene:'notes'},2);
 assert.equal(s.scene(5,'listen'),'notes');s.dismiss();assert.equal(s.scene(5,'listen'),'listen');
 s.show({scene:'widget_catalog'},6);s.setState('off');assert.equal(s.scene(7,'ambient'),'off');
 s.setState('listen');assert.equal(s.scene(8,'listen'),'listen');
});
test('timer completion briefly overlays content and restores it through conversation',()=>{
 const s=new Stage();s.show({scene:'widget_catalog'},0);s.show({scene:'timer',done:'Pasta',hold:8},100);
 s.setState('speak');assert.equal(s.scene(1000,'speak'),'timer');assert(s.dock);
 assert.equal(s.scene(8100,'speak'),'widget_catalog');
});
test('explicit transient displays retain bounded lifetimes without a previous stage',()=>{
 const s=new Stage();s.show({scene:'weather',transient:true,hold:5},0);
 assert.equal(s.scene(4000,'listen'),'weather');assert.equal(s.scene(5000,'listen'),'listen');
});
const {Center}=require('../display-stage.js');
test('center stays sticky or rotates only through available content',()=>{
 const c=new Center({scenes:['ambient','now_playing','weather'],rotate:true,seconds:30});
 assert.equal(c.scene(0),'ambient');assert.equal(c.scene(30000),'now_playing');
 assert.equal(c.scene(60000),'weather');assert.equal(c.scene(90000),'ambient');
 assert.equal(c.scene(30000,s=>s!=='now_playing'),'weather');
 c.configure({scenes:['now_playing']});assert.equal(c.scene(999999),'now_playing');
 assert.equal(c.scene(0,()=>false),'ambient');
 assert.deepEqual(new Center(JSON.parse(JSON.stringify(c))).toJSON(),c.toJSON());
});
test('center settings reject unsupported scenes and bound rotation speed',()=>{
 const c=new Center({scenes:['off','listen','unknown'],seconds:1,rotate:true});
 assert.deepEqual(c.scenes,['ambient']);assert.equal(c.seconds,15);
 c.configure({scenes:['clock','clock'],seconds:99999});
 assert.deepEqual(c.scenes,['clock']);assert.equal(c.seconds,3600);
});
test('automatic center prefers available music and otherwise the clock',()=>{
 const c=new Center();
 assert.equal(c.scene(0),'now_playing');
 assert.equal(c.scene(999999,s=>s!=='now_playing'),'ambient');
 c.configure({mode:'rotation',scenes:['ambient','now_playing'],seconds:30});
 assert.equal(c.scene(30000),'now_playing');
 c.configure({mode:'pinned',scenes:['weather']});assert.equal(c.scene(123),'weather');
});

test('a saved scene restores the underlying view and survives a temporary overlay',()=>{
 const stage = new Stage();
 stage.show({scene:'weather_week'},0);
 stage.show({scene:'ambient',transient:true,hold:15,preset:{name:'morning',brightness:.35,widgets:{}}},1000);
 assert.equal(stage.scene(2000,'clock'),'ambient');
 stage.show({scene:'wiki',transient:true,hold:2},3000);
 assert.equal(stage.scene(4000,'clock'),'wiki');
 assert.equal(stage.scene(6000,'clock'),'ambient');
 assert.equal(stage.scene(17000,'clock'),'weather_week');
 assert.equal(stage.preset,null);
});
