/* Main-stage content and conversation state have independent lifetimes. */
(function(root){
  'use strict';
  class Stage {
    constructor(){ this.content = null; this.overlay = null; this.preset = null; this.state = 'ambient'; this.centerTaken = false; }
    show(message,now){
      if (message.scene === 'agents') return;
      if (message.scene === 'off'){ this.setState('off'); return; }
      if (this.state === 'off') this.state = 'ambient';
      if (message.preset){
        this.preset = {scene:message.scene, until:now+Math.max(1,message.hold || 180)*1000, ...message.preset};
      } else if (message.done || message.transient){
        this.overlay = {scene:message.scene, until:now + Math.max(1,message.hold || 8)*1000};
      } else {
        this.overlay = null;
        this.preset = null;
        this.content = message.scene;
      }
    }
    setState(state){
      this.state = state;
      if (state === 'off') this.dismiss();
    }
    dismiss(){ this.content = null; this.overlay = null; this.preset = null; }
    scene(now,fallback){
      if (this.state === 'off') return 'off';
      if (this.overlay && now >= this.overlay.until) this.overlay = null;
      if (this.preset && now >= this.preset.until) this.preset = null;
      return this.overlay?.scene || this.preset?.scene || this.content || fallback;
    }
    // small at the bottom while she talks over something on screen: a requested view, or a widget
    // he put in the center (centerTaken, set by the page)
    get dock(){ return (!!(this.content || this.overlay) && !['idle','listen','think','speak'].includes(this.overlay?.scene || this.content) || !!this.centerTaken) && ['listen','think','speak'].includes(this.state); }
  }
  // Resting choices never replace an explicit request, conversation or timer.
  class Center {
    constructor(options = {}){ this.configure(options); }
    configure(options){
      options = options && typeof options === 'object' ? options : {};
      this.mode = ['auto','pinned','rotation'].includes(options.mode) ? options.mode : options.scenes ? (options.rotate ? 'rotation' : 'pinned') : 'auto';
      const allowed = ['ambient','clock','now_playing','weather','notes'];
      this.scenes = [...new Set((this.mode === 'auto' ? ['now_playing','ambient'] : Array.isArray(options.scenes) ? options.scenes : ['ambient'])
        .filter(s => allowed.includes(s)))];
      if (!this.scenes.length) this.scenes = ['ambient'];
      this.seconds = Math.min(3600, Math.max(15, Number(options.seconds) || 30));
      this.rotate = this.mode === 'rotation';
    }
    scene(now, available = () => true){
      const scenes = this.scenes.filter(available);
      return scenes.length ? scenes[this.rotate ? Math.floor(now / (this.seconds * 1000)) % scenes.length : 0] : 'ambient';
    }
    toJSON(){ return {mode:this.mode, scenes:this.scenes, seconds:this.seconds, rotate:this.rotate}; }
  }
  if (typeof module !== 'undefined' && module.exports) module.exports = {Stage,Center};
  else root.GlassStage = {Stage,Center};
})(typeof globalThis !== 'undefined' ? globalThis : this);
