/* The video glassd plays in the page (glassd/src/video.rs): a <video> fed from /video/media, drawn
   by pixels.html inside the swarm's "video" scene as a texture. glassd sends
   {"t":"video_page","g","src","volume","aspect","title","offset","duration"} to start a stream (a new file, or a seek),
   {"t":"video_page","volume"} and {"t":"video_page","cmd":"pause"|"play"|"stop"}; subtitles come as
   {"t":"video_page","g","subs":url|null,"base","label"}: WebVTT cues in the file's time, read as they
   stream in and shifted by base (where this stream starts in the file) onto the <video>'s clock; the
   page draws caption() over the picture. The page reports
   {"t":"video_state","g","time","paused","ended"?,"error"?,"title","waiting"} back over the
   WebSocket: every 2 s while a video is loaded, and at once when glassd (re)connects, so a restarted
   glassd learns what's on the stage. Anything this page can't play is reported as an error, and glassd
   hands it to mpv. The screen report carries describe(): what she can say is on the stage. */
(function(root){
  'use strict';
  const v = document.createElement('video');
  v.playsInline = true; v.preload = 'auto'; v.muted = false;
  v.style.cssText = 'position:fixed;width:2px;height:2px;opacity:0;pointer-events:none;left:0;top:0';
  const attach = () => document.body && !v.isConnected && document.body.appendChild(v);
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', attach); else attach();

  // offset: where in the file this stream starts; length: the file's (the stream's own grows as it loads)
  let g = 0, title = '', aspect = 16 / 9, send = null, fresh = true, offset = 0, length = null, audio = null;
  // the subtitles shown: {g, ctl, cues: [{start, end, text}], base, label}
  let subs = null;
  function stopSubs(){ if (subs) subs.ctl.abort(); subs = null; }
  const secs = x => x.trim().split(':').reduce((a, b) => a * 60 + Number(b), 0);
  function addCue(s, block){
    const lines = block.split('\n'), k = lines.findIndex(l => l.includes('-->'));
    if (k < 0) return;
    const [a, b] = lines[k].split('-->');
    const text = lines.slice(k + 1).join('\n').replace(/<[^>]*>/g, '').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').trim();
    if (text) s.cues.push({start: secs(a) - s.base, end: secs(b.trim().split(/\s+/)[0]) - s.base, text});
  }
  async function loadSubs(m){
    stopSubs();
    const s = subs = {g: m.g, ctl: new AbortController(), cues: [], base: Number(m.base) || 0, label: m.label || 'on'};
    try {
      const r = await fetch(m.subs, {signal: s.ctl.signal});
      if (!r.ok || !r.body) return;
      const rd = r.body.getReader(), dec = new TextDecoder();
      let buf = '';
      for (;;){
        const {value, done} = await rd.read();
        if (done) break;
        buf = (buf + dec.decode(value, {stream: true})).replace(/\r/g, '');
        let i;
        while ((i = buf.indexOf('\n\n')) >= 0){ addCue(s, buf.slice(0, i)); buf = buf.slice(i + 2); }
      }
      addCue(s, buf);
    } catch (e) {}
  }
  // the cue (or cues) on now
  function caption(){
    if (!subs || subs.g !== g) return '';
    const t = v.currentTime, on = [];
    for (const c of subs.cues) if (c.start <= t && t < c.end) on.push(c.text);
    return on.join('\n');
  }
  const clamp = x => Math.max(0, Math.min(1, Number(x) || 0));
  function describe(){
    return {title, time: Math.round(offset + v.currentTime), duration: length ? Math.round(length) : null,
            paused: v.paused, ended: v.ended, waiting: !v.paused && !v.ended && v.readyState < 3,
            audio, subtitles: subs && subs.g === g ? subs.label : 'off'};
  }
  function report(extra){
    if (!g || !send) return;
    send({t: 'video_state', g, time: v.currentTime, paused: v.paused, title, waiting: describe().waiting, ...extra});
  }
  v.addEventListener('playing', () => report());

  // How loud the video's own soundtrack is, for its wisps: a copy of its audio (captureStream)
  // into an analyser that plays into a silent gain, so what you hear is untouched and the room's
  // mic, which barely hears the speaker, isn't needed. Re-attached when a new file brings a new
  // audio track.
  let actx = null, cap = null, an = null, anSrc = null, anTrack = '', anBuf = null;
  function listen(){
    try {
      if (!v.captureStream) return;
      cap ||= v.captureStream();
      const tr = cap.getAudioTracks()[0];
      if (!tr || tr.id === anTrack) return;
      actx ||= new AudioContext();
      if (actx.state === 'suspended') actx.resume();
      if (anSrc) anSrc.disconnect();
      anSrc = actx.createMediaStreamSource(new MediaStream([tr]));
      if (!an){
        an = actx.createAnalyser(); an.fftSize = 1024; anBuf = new Float32Array(an.fftSize);
        const silent = actx.createGain(); silent.gain.value = 0;
        an.connect(silent); silent.connect(actx.destination);
      }
      anSrc.connect(an);
      anTrack = tr.id;
    } catch (_) { anTrack = ''; }
  }
  v.addEventListener('playing', listen);
  // its loudness now, 0 (-50 dB or quieter, or paused) .. 1 (-10 dB)
  function level(){
    if (!an || !g || v.paused) return 0;
    an.getFloatTimeDomainData(anBuf);
    let s = 0;
    for (let i = 0; i < anBuf.length; i++) s += anBuf[i] * anBuf[i];
    const db = 10 * Math.log10(s / anBuf.length + 1e-12);
    return Math.max(0, Math.min(1, (db + 50) / 40));
  }
  v.addEventListener('pause', () => report());
  v.addEventListener('ended', () => report({ended: true}));
  v.addEventListener('error', () => {
    const e = v.error;
    if (g && v.getAttribute('src')) report({error: e ? (e.message || 'media error ' + e.code) : 'media error'});
  });
  setInterval(() => { if (g) report(); }, 2000);
  // only upload a frame when there's a new one: the swarm draws at 60, the show at 24
  if (v.requestVideoFrameCallback){
    const onFrame = () => { fresh = true; v.requestVideoFrameCallback(onFrame); };
    v.requestVideoFrameCallback(onFrame);
  }

  root.glassVideo = {
    el: v,
    get title(){ return title; },
    get aspect(){ return aspect; },
    /** A video is loaded (it may still be buffering). */
    active(){ return !!g; },
    /** What's on the stage, for the screen report (null with nothing loaded). */
    describe(){ return g ? describe() : null; },
    /** Report now: glassd just (re)connected. With nothing loaded, say so: a reloaded page has
        lost the video glassd is still playing, and glassd sends it again from where it was. */
    report(sender){
      if (sender) send = sender;
      if (g) report();
      else if (send) send({t: 'video_state', g: 0, empty: true});
    },
    /** A frame is there to draw. */
    ready(){ return !!g && v.readyState >= 2 && v.videoWidth > 0; },
    /** A new frame since the last call (always true without requestVideoFrameCallback). */
    fresh(){ if (!v.requestVideoFrameCallback) return true; const f = fresh; fresh = false; return f; },
    /** The subtitle text on now ('' for none). */
    caption,
    /** The soundtrack's loudness now, 0..1 (null before it can be heard). */
    level(){ return an ? level() : null; },
    handle(m, sender){
      if (sender) send = sender;
      if ('subs' in m){
        if (!m.subs) stopSubs();
        else if (m.g === g) loadSubs(m);
        return;
      }
      if (m.src){
        stopSubs();
        g = m.g || 0; fresh = true; audio = m.audio || null;
        if (m.title) title = m.title;
        offset = Number(m.offset) || 0; length = Number(m.duration) > 0 ? Number(m.duration) : null;
        if (m.aspect > 0) aspect = m.aspect;
        v.volume = clamp(m.volume);
        v.src = m.src;
        // a newer load (the next file, a seek) cancels this play(): that's not the file failing
        v.play().catch(e => { if (!(e && e.name === 'AbortError')) report({error: String(e && e.message || e)}); });
        return;
      }
      if (m.volume != null) v.volume = clamp(m.volume);
      if (m.cmd === 'pause') v.pause();
      else if (m.cmd === 'play') v.play().catch(() => {});
      else if (m.cmd === 'stop'){ g = 0; stopSubs(); v.pause(); v.removeAttribute('src'); v.load(); }
    }
  };
})(window);
