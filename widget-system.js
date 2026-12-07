/* Shared widget model and scheduler. Pure data: usable by the display and Node tests. */
(function(root){
  'use strict';
  const TIERS = {ambient: 1, activity: 2, attention: 3};
  // Small widgets live in the corners. Medium and wide ones live on the shelf, a band across
  // the lower screen used only while she's resting: two medium halves (the left shelf and the
  // right shelf), or one wide across both (the whole shelf). A large one is the center: the
  // double-height place over the shelf where the clock (or the music) rests, his to give.
  const SLOTS = ['top-left', 'top-right', 'bottom-left', 'bottom-right'];
  const SHELF = ['shelf-left', 'shelf-right'];
  const CENTER = 'center';
  const SIZES = ['small', 'medium', 'wide', 'large'];
  // kinds with something to show in the double-height center (the rest have nothing more than a corner)
  const CENTER_KINDS = ['list', 'checklist', 'trend', 'meter', 'progress', 'now_playing', 'story', 'gauges', 'forecast', 'message', 'video'];
  // what each kind asks for unless the sender or the household says otherwise
  const DEFAULT_SIZE = {stat:'small', countdown:'small', message:'small', progress:'small', meter:'small',
    list:'medium', checklist:'medium', trend:'medium', now_playing:'medium', story:'wide', gauges:'medium', forecast:'wide', video:'wide'};
  const SHELF_SCENES = ['ambient', 'listen', 'think', 'speak', 'center_widget'];
  const EXTERNAL_KINDS = ['stat', 'countdown', 'list', 'checklist', 'progress', 'trend', 'meter', 'now_playing', 'story', 'gauges'];
  const DWELL_MS = 20000;
  function countdownText(ends, now){
    const seconds = Math.max(0, Math.ceil((ends - now) / 1000));
    if (!seconds) return 'Done';
    const d = Math.floor(seconds / 86400), h = Math.floor(seconds / 3600), m = Math.floor(seconds / 60) % 60;
    const p = n => String(n).padStart(2, '0');
    // a day or more away: days and hours ("6d 22h"); seconds only matter on the last day
    if (d) return h % 24 ? `${d}d ${h % 24}h` : `${d}d`;
    return h ? `${h}:${p(m)}:${p(seconds % 60)}` : `${p(m)}:${p(seconds % 60)}`;
  }
  const fmtNum = n => Number.isInteger(n) ? String(n) : String(Math.round(n * 10) / 10);
  // Every kind has a small form, used in a corner whenever the shelf isn't available.
  // Kinds without one (the forecast) are left out then.
  // A small form keeps its widget's icon. A list shows one row at a time, a new one every
  // ROW_MS (by the clock, so every display agrees), with where it is in the caption.
  const ROW_MS = 6000;
  function smallForm(kind, d, now = 0){
    const small = smallFormOf(kind, d, now);
    return small && d.icon && !small.data.icon ? {...small, data:{...small.data, icon:d.icon}} : small;
  }
  function smallFormOf(kind, d, now){
    // a stat with a picture (a game's cover): the cover beside its name, the number under it
    if (kind === 'stat' && d.art) return {kind:'message', data:{headline:String(d.label || d.value), caption:String(d.value).toUpperCase(), art:d.art, state:'idle', source:''}};
    if (['stat','countdown','message','video'].includes(kind)) return {kind, data:d};
    // the forecast folded: what it's like out right now (with days on the board, the
    // ride-along 'now' is the only place that still knows); older hour shapes still work
    if (kind === 'forecast' && d.now)
      return {kind:'stat', data:{value:`${d.now.temp}°`, label:d.now.label ? d.now.label[0].toUpperCase() + d.now.label.slice(1) : 'Outside', icon:d.now.icon}};
    if (kind === 'forecast' && d.hours.length)
      return {kind:'stat', data:{value:`${d.hours[0].temp}°`, label:d.hours[0].label === 'Now' ? (d.sky ? d.sky[0].toUpperCase() + d.sky.slice(1) : 'Outside') : d.hours[0].label, icon:d.hours[0].icon}};
    if (kind === 'list' && d.items.length){
      // A corner shows one row at a time, a new one every ROW_MS, never a bare count: a count
      // ("3" under RECENT WORK, "1 running" under HERMES) said nothing about what was done
      // (2026-12-04). A short reading leads ("22k tokens", named below as "TODAY · 3/4"); a status
      // row (a task and how it's going) or a long one leads with its words, wrapped to the
      // corner's second line, its value below.
      // What's running or failing comes round first.
      const urgent = i => i.state === 'error' || i.state === 'warn' ? 0 : i.state === 'running' ? 1 : 2;
      const rows = d.items.map((i, k) => [i, k]).sort((a, b) => urgent(a[0]) - urgent(b[0]) || a[1] - b[1]).map(([i]) => i);
      const n = rows.length, k = Math.floor(now / ROW_MS) % n, i = rows[k];
      const where = n > 1 ? ` · ${k + 1}/${n}` : '';
      const reading = i.value && !i.state && String(i.value).length <= 14 && String(i.text).length <= 16;
      const caption = reading ? i.text : i.value ? i.value : d.label;
      return {kind:'message', data:{headline:reading ? String(i.value) : String(i.text),
        caption:String(caption).toUpperCase() + where, source:i.source || d.mark || '', state:i.state || 'idle'}};
    }
    if (kind === 'checklist' && d.items.length){
      // what's next says more than a count: the first thing not done, wrapped to the corner's
      // second line (it used to count whenever that ran past 18 characters)
      const done = d.items.filter(i => i.ok).length, next = d.items.find(i => !i.ok);
      if (next)
        return {kind:'message', data:{headline:String(next.text), caption:`${String(d.label).toUpperCase()} · ${done}/${d.items.length} DONE`, source:'', state:'idle'}};
      return {kind:'stat', data:{value:`${done}/${d.items.length}`, label:d.label}};
    }
    if (kind === 'progress') return {kind:'stat', data:{value:`${Math.round(d.percent)}%`, label:d.label, percent:d.percent}};
    if (kind === 'trend' && d.points.length) return {kind:'stat', data:{value:fmtNum(d.points[d.points.length - 1]) + (d.unit || ''), label:d.label}};
    if (kind === 'meter') return {kind:'stat', data:{value:fmtNum(d.value) + (d.unit || ''), label:d.label}};
    // a news story in a corner: its headline (wrapped to two lines), its source under it, its picture beside
    // gauges in a corner: the same dials, small, four across (the page lays them out)
    if (kind === 'gauges' && d.gauges.length) return {kind:'gauges', data:d};
    if (kind === 'story') return {kind:'message', data:{headline:d.headline, caption:String(d.label || 'NEWS').toUpperCase(), source:'', state:'idle', ...(d.art ? {art:d.art} : {})}};
    if (kind === 'now_playing') return {kind:'message', data:{headline:d.title, caption:(d.artist || d.label || 'NOW PLAYING').toUpperCase(), source:'', state:'running', ...(d.art ? {art:d.art} : {})}};
    return null;
  }
  // a sender record's display data: its own fields, without the bookkeeping
  function externalData(w, now){
    const {source, id, kind, tier, priority, expires_ms, size, ...fields} = w;
    if (kind === 'countdown') return {value:countdownText(w.ends_ms, now), label:w.label};
    // a corner or the shelf shows the first five rows; the rest are for the full-screen view. A list
    // of plain rows (headlines, to-dos) keeps them all: the shelf shows it a page at a time.
    const plain = kind === 'list' && Array.isArray(fields.items) && !fields.items.some(i => i.state || i.source || (Array.isArray(i.points) && i.points.length > 1));
    if (!plain && !fields.dense && Array.isArray(fields.items) && fields.items.length > 5) return {...fields, items:fields.items.slice(0, 5), more:fields.items.length - 5};
    return fields;
  }
  function externalPreview(w, now){
    const small = smallForm(w.kind, externalData(w, now));
    return small ? String(small.data.value ?? small.data.headline) : '';
  }
  function clockTime(ms){
    const d = new Date(ms), h = d.getHours() % 12 || 12;
    return `${h}:${String(d.getMinutes()).padStart(2, '0')} ${d.getHours() < 12 ? 'AM' : 'PM'}`;
  }
  function candidates(s, now){
    const out = [];
    const preset = s.sceneWidgets || null;
    // A scene places like a household pin, and its slot carries the size: the center is the
    // double-height place, a shelf half or the whole shelf fills the shelf, a corner stays small.
    const presetSize = slot => slot === 'center' ? 'large' : slot === 'shelf' ? 'wide'
      : SHELF.includes(slot) ? 'medium' : 'small';
    const prefs = preset ? {...s.preferences, ...Object.fromEntries(Object.entries(preset).map(([id,slot]) =>
      [id,{pinned:true,slot,size:presetSize(slot)}]))} : (s.preferences || {});
    const add = (id, kind, tier, preferred, data, extra = {}) => out.push({
      id, kind, tier, preferred, data, priority: 0, pinned: false, size:DEFAULT_SIZE[kind] || 'small', ...extra,
    });
    const timers = s.timers.filter(t => t.ends_ms > now).sort((a,b) => a.ends_ms - b.ends_ms);
    if (timers.length && s.scene !== 'timer'){
      const t = timers[0], tier = t.ends_ms - now <= 60000 ? 'attention' : 'activity';
      const one = {value:countdownText(t.ends_ms, now), label:t.label, more:timers.length - 1};
      // several running: all of them, as a list on the shelf
      if (timers.length > 1) add('local/timer', 'list', tier, 'top-left', {label:'Timers',
        items:timers.slice(0, 5).map(x => ({text:x.label, value:countdownText(x.ends_ms, now)}))},
        {pinned:true, deadline:t.ends_ms, small:{kind:'countdown', data:one}});
      else add('local/timer', 'countdown', tier, 'top-left', one, {pinned:true, deadline:t.ends_ms});
    } else if (timers.length > 1){
      // the soonest timer is full screen; the next one waits in a corner
      const t = timers[1];
      add('local/timer', 'countdown', t.ends_ms - now <= 60000 ? 'attention' : 'activity', 'top-left',
        {value:countdownText(t.ends_ms, now), label:t.label, more:timers.length - 2}, {pinned:true, deadline:t.ends_ms});
    }
    // the seven-day board draws days, not the current hour, so the today corner keeps its
    // place; only the hours fallback (older states) starts with a Now column, and then a
    // separate weather corner would say it twice — unless the household pinned it, which always wins
    const skyHours = (s.sky && s.sky.hours) || [];
    // '7' means seven columns on the shelf's ~70 px each: a detail role never grows, and
    // "Tomorrow" at 14 px only barely fits — so column two speaks its weekday when it can
    const skyWeek = ((s.sky && s.sky.week) || []).map(d => {
      let label = d.day;
      if (label === 'Tomorrow'){
        const dt = d.date ? new Date(d.date + 'T12:00:00') : null;
        label = dt && !Number.isNaN(dt.getTime()) ? dt.toLocaleDateString('en-GB', {weekday:'short'}) : 'Tmrw';
      }
      return {label, temp:d.hi, icon:d.icon};
    });
    const boardShowsNow = skyHours.length > 0 && skyWeek.length === 0;
    const weatherPinned = !!prefs['local/weather']?.pinned;
    // "weather tomorrow" answers with tomorrow's high — it must never sit in the corner
    // wearing today's name; the sky's current reading rides in instead, if there is one
    const today = s.weather && s.weather.when === 'tomorrow'
      ? (Number.isFinite(s.sky?.temp)
        ? {temp:Math.round(s.sky.temp), label:(s.sky.label || 'outside').replace(/^./, c=>c.toUpperCase()), icon:s.sky.icon} : null)
      : s.weather;
    if (today && (s.weatherUntil > now || weatherPinned) && s.scene !== 'weather' && (weatherPinned || !boardShowsNow)){
      add('local/weather', 'stat', 'ambient', 'top-right',
        {value:`${today.temp}°`, label:today.label, icon:today.icon});
    }
    // The inbox already orders by urgency. Delivery (speech/chimes) stays with the daemon.
    const notes = s.notes.filter(n => !n.expires_ms || n.expires_ms > now);
    // the full notes view has them all; no corner copy underneath
    if (notes.length && s.scene !== 'notes'){
      const n = notes[0];
      // a long note gets the whole shelf (the forecast steps aside); a short one half
      const long = (n.title || '').length + (n.body || '').length > 120;
      // on the shelf a note has room for its whole body; in a corner it keeps its own row
      add('local/notes', 'message', n.level === 'urgent' ? 'attention' : n.level === 'notice' ? 'activity' : 'ambient', 'bottom-left', {
        headline:n.title, body:n.body || '', noteId:n.id, caption:n.from.toUpperCase() + (notes.length > 1 ? ` · +${notes.length-1} MORE` : ''),
        source:n.from, state:n.level === 'urgent' ? 'error' : n.level === 'notice' ? 'running' : 'idle',
      }, {pinned:n.level !== 'info', size:long ? 'wide' : 'medium'});
    }
    // the week across the shelf (from glassd's sky report): the one place the outside
    // temperature lives, so nothing else needs to repeat it
    // (the weather scene is the forecast, full size)
    if (skyHours.length && s.scene !== 'weather' && s.scene !== 'weather_week'){
      const nowCol = Number.isFinite(s.sky.temp) ? [{label:'Now', temp:s.sky.temp, icon:s.sky.icon}] : [];
      // the board IS the seven days: each column is a day (Today first), its high and its icon;
      // the hour strip stays as the fallback shape in case a state carries only that.
      // 'now' rides along so the folded corner form can still tell what it's like out right now
      const now = Number.isFinite(s.sky.temp) ? {temp:Math.round(s.sky.temp), label:s.sky.label || '', icon:s.sky.icon} : null;
      add('local/forecast', 'forecast', 'ambient', 'top-right', {label:'7-Day', sky:s.sky.label || '', now, hours:(skyWeek.length ? skyWeek : [...nowCol, ...skyHours]).slice(0, 7)});
    }
    // what's left of today's calendar
    const events = (s.agenda || []).filter(e => (e.end_ms || e.start_ms) > now).sort((a,b) => a.start_ms - b.start_ms);
    if (events.length && preset && Object.hasOwn(preset,'local/agenda')){
      const event = events.find(e => !e.all_day && e.start_ms >= now) || events.find(e => !e.all_day) || events[0];
      const time = event.all_day ? 'All day' : event.start_ms <= now ? 'Now' : clockTime(event.start_ms);
      add('local/agenda','message','ambient','bottom-right',{headline:event.title,caption:time,source:'',state:'idle'});
    } else if (events.length){
      const soon = events[0].start_ms - now <= 15 * 60000 && events[0].start_ms > now;
      add('local/agenda', 'list', soon ? 'activity' : 'ambient', 'bottom-right', {label:'Today',
        items:events.slice(0, 5).map(e => ({text:e.title, value:e.all_day ? 'All day' : e.start_ms <= now ? 'Now' : clockTime(e.start_ms)}))});
    }
    // the network, only while something's wrong (glassd net.rs): offline can't be hidden
    const net = s.network || [];
    if (net.length){
      const offline = net.some(i => i.level === 'offline');
      add('local/network', 'message', offline ? 'attention' : 'activity', 'top-left', {
        headline:net[0].title, body:net.slice(1).map(i => i.title).concat(net[0].detail ? [net[0].detail] : []).join(' · '),
        caption:'NETWORK', source:'network', state:offline ? 'error' : 'running',
      }, {pinned:true});
    }
    // the video playing in the page (glassd video.rs), when it isn't full screen: across the shelf
    // while she rests, a corner otherwise, wherever the household puts it
    if (s.video && s.scene !== 'video')
      add('local/video', 'video', 'activity', 'bottom-left', {aspect:s.video.aspect || 16 / 9}, {pinned:true});
    for (const w of s.external){
      if (w.source === 'axon' && w.id === 'activity' || w.expires_ms <= now || !EXTERNAL_KINDS.includes(w.kind)) continue;
      // External data may ask for activity space, but cannot claim the attention tier.
      const completed = w.kind === 'countdown' && w.ends_ms <= now;
      const busy = w.kind === 'countdown' || w.kind === 'progress';
      const tier = !completed && (w.tier === 'activity' || (!w.tier && busy)) ? 'activity' : 'ambient';
      const size = w.size, data = externalData(w, now);
      // Hermes's own lists carry his mark beside each row in a corner
      if (w.kind === 'list' && (w.source === 'hermes' || w.source === 'glass' && w.id === 'hermes')) data.mark = 'hermes';
      add(`sender/${w.source}/${w.id}`, w.kind, tier, w.kind === 'countdown' ? 'top-left' : 'bottom-right', data,
        {priority:Math.max(0, Math.min(10, w.priority || 0)), deadline:w.ends_ms,
          // a sender's large is the whole shelf: the center is the household's to give
          ...(SIZES.includes(size) ? {size:size === 'large' ? 'wide' : size} : {})});
    }
    // Dark screens and full-screen widget and note views have no scheduled widgets.
    if (s.scene === 'off' || s.scene === 'notes' || s.scene === 'widget') return [];
    // The shelf stays while she rests and through a conversation (her ring sits above it, the
    // dock below); a full scene (weather, a timer...) needs the lower screen,
    // so shelf widgets fold into their small forms then.
    const resting = SHELF_SCENES.includes(s.scene);
    // music in the center makes room for a shelf widget the household pinned (its cover moves up)
    const keepsPinned = s.scene === 'now_playing';
    return out.flatMap(w => {
      if (preset && !Object.hasOwn(preset,w.id) && w.tier !== 'attention') return [];
      const p = prefs[w.id];
      // Household display preferences never conceal attention alerts.
      if (p && p.hidden && w.tier !== 'attention') return [];
      // the center only for what he pinned there, and only a kind with something to show in it
      if (p && SIZES.includes(p.size)) w = {...w, size:p.size === 'large' && !(p.pinned && CENTER_KINDS.includes(w.kind)) ? 'wide' : p.size};
      // the left or the right shelf he named: a half, on that side
      else if (p && SHELF.includes(p.slot)) w = {...w, size:'medium'};
      // put in a corner ("pin glass health to the top"): a shelf widget goes there in its corner form
      else if (p && SLOTS.includes(p.slot) && w.size !== 'small') w = {...w, size:'small'};
      const nativelySmall = ['stat', 'countdown', 'message', 'video', 'gauges'].includes(w.kind) && !(w.kind === 'stat' && w.data.art);
      const shelfOk = resting || (keepsPinned && p && p.pinned);
      if ((w.size !== 'small' && !shelfOk) || (w.size === 'small' && !nativelySmall)){
        const small = w.small || smallForm(w.kind, w.data, now);
        if (!small) return [];
        w = {...w, ...small, size:'small'};
      }
      w = {...w}; delete w.small;
      if (!p) return [w];
      return [{...w, tier:w.tier==='attention' ? w.tier : p.pinned ? 'activity' : p.tier || w.tier,
        pinned:p.pinned || w.pinned, userPinned:!!p.pinned, pinnedAt:p.pinned ? p.at_ms || 0 : 0,
        preferred:SLOTS.includes(p.slot) ? p.slot : w.preferred, placed:SLOTS.includes(p.slot),
        ...(SHELF.includes(p.slot) && w.size === 'medium' ? {shelfSide:p.slot} : {})}];
    });
  }
  function catalog(s, now){
    const prefs = s.preferences || {};
    const descriptions = {
      'local/timer': 'See how much time is left without asking.',
      'local/weather': 'Check the conditions before heading out.',
      'local/notes': 'Keep reminders and messages in sight.',
      'local/forecast': 'See the week ahead at a glance.',
      'local/agenda': 'See what’s coming up on your calendar.',
      'local/network': 'Spot connection problems as they happen.',
      'template/stat': 'Keep a number or short status in view.',
      'template/countdown': 'Count down quietly without an alarm.',
      'template/list': 'Keep a short list handy at a glance.',
      'template/progress': 'See how far along a task is.',
    };
    const kindDescriptions = {
      stat: 'Check the latest reading at a glance.',
      countdown: 'See how much time is left.',
      list: 'Scan the latest items and their status.',
      checklist: 'See what’s done and what’s left.',
      progress: 'See how far along the work is.',
      trend: 'See how a reading has changed.',
      meter: 'See where a reading sits in its range.',
      now_playing: 'See what’s playing in the room.',
      story: 'Read the latest update in place.',
      gauges: 'Scan several readings together.',
    };
    const senderDescriptions = {
      'glass/hermes': 'See recent Hermes work and how it ended.',
      'sonos/now': 'See what the room’s speakers are playing.',
      'things/today': 'Keep today’s to-dos in sight.',
      'pulse/playing': 'See what you’ve been playing lately.',
      'pulse/thrust': 'See which repos have recent activity.',
      'pulse/fleet': 'Spot hosts that need attention.',
    };
    const card = (id,name,preview,detail,phrase,example=false,description=descriptions[id]) => ({id,name,preview,detail,phrase,example,description,
      status:prefs[id]?.hidden ? 'Hidden' : prefs[id]?.pinned ? 'Pinned' : 'Automatic'});
    const timer = s.timers.find(t=>t.ends_ms>now), note=s.notes[0];
    const hour = s.sky && s.sky.hours && s.sky.hours[0], event = (s.agenda || []).find(e => (e.end_ms || e.start_ms) > now);
    return [
      card('local/timer','Timer',timer ? countdownText(timer.ends_ms,now) : '05:00',timer ? timer.label : 'Appears when you set a timer','Set a timer for 5 minutes',!timer),
      card('local/weather','Today\'s Weather',s.weather ? `${s.weather.temp}°` : '72°',s.weather ? s.weather.label : 'Conditions right now','Pin today\'s weather',!s.weather),
      card('local/notes','Notes',note ? note.title : 'A note for later',note ? note.body || note.from : 'Messages from you and your agents','Leave a note that…',!note),
      card('local/forecast','7-Day Forecast',hour ? `${hour.temp}°` : '58°','Seven days across the shelf or full screen','Show the seven day forecast',!hour),
      card('local/agenda','Agenda',event ? event.title : 'Standup','Today, from your calendar link','Show my agenda',!event),
      card('local/network','Network',(s.network || [])[0]?.title || 'Offline','Appears only when the network has a problem','Is the network okay?',!(s.network || []).length),
      ...s.external.filter(w=>!(w.source === 'axon' && w.id === 'activity') && w.expires_ms>now && EXTERNAL_KINDS.includes(w.kind)).map(w=>card(`sender/${w.source}/${w.id}`,w.label || w.title,externalPreview(w,now),w.source,`Hide ${w.label || w.title}`,false,senderDescriptions[`${w.source}/${w.id}`] || kindDescriptions[w.kind])),
      {...card('template/stat','Custom status','3','A number or short status','Make a widget for…',true),status:'Available'},
      {...card('template/countdown','Countdown','02:30','A quiet countdown, without an alarm','Make a countdown widget…',true),status:'Available'},
      {...card('template/list','List','Groceries','Up to five rows, like a shopping list','Put my shopping list up',true),status:'Available'},
      {...card('template/progress','Progress','62%','How far along something is','Make a progress widget…',true),status:'Available'},
    ];
  }
  // Preserve every word, explicit paragraph break and Unicode character.
  function wrapText(text, width, measure){
    const lines = [];
    for (const paragraph of String(text || '').split(/\r?\n/)){
      let line = '';
      for (const word of paragraph.split(/\s+/).filter(Boolean)){
        if (line && measure(line+' '+word) <= width){ line += ' '+word; continue; }
        if (line){ lines.push(line); line = ''; }
        for (const char of word){
          if (line && measure(line+char) > width){ lines.push(line); line = ''; }
          line += char;
        }
      }
      lines.push(line);
    }
    return lines;
  }
  function layoutSlots(widgets) {
    const placed = new Map(widgets.map(widget => [widget.slot, widget]));
    return [...SLOTS, CENTER, ...SHELF].map(slot => {
      const widget = placed.get(slot) || (SHELF.includes(slot) ? placed.get('shelf') : null);
      const data = widget?.data;
      const label = data ? (data.label || data.title || data.headline || widget.id.split('/').at(-1)) : '';
      return {slot, label, shared:widget?.slot === 'shelf'};
    });
  }
  function compare(a,b){
    // among his pins, the one he asked for last comes first: with the shelf full, a new pin gets its
    // half and an older large one shrinks to the other half, rather than the new one never showing
    return TIERS[b.tier] - TIERS[a.tier] || Number(b.pinned) - Number(a.pinned) || Number(!!b.userPinned) - Number(!!a.userPinned) ||
      (b.pinnedAt || 0) - (a.pinnedAt || 0) || b.priority - a.priority || (a.deadline || Infinity) - (b.deadline || Infinity) || a.id.localeCompare(b.id);
  }
  function shuffled(ids){
    // Fisher-Yates: a sweep deals every widget exactly once, but in a fresh order each time,
    // so the cycle doesn't read as "I'm always seeing the same ones" (issue #48)
    const a = [...ids];
    for (let i = a.length - 1; i > 0; i--){
      const j = Math.floor(Math.random() * (i + 1));
      [a[i], a[j]] = [a[j], a[i]];
    }
    return a;
  }
  function swept(rotating){
    // the deal order for one sweep: shuffled, but priority stays priority (equal priority and
    // deadline shuffle among themselves), and within a run larges alternate with mediums so a
    // large can't be starved by two mediums taking the shelf's units one at a time
    const runs = [];
    for (const w of rotating){
      const last = runs[runs.length-1];
      if (last && last[0].priority === w.priority && (last[0].deadline || 0) === (w.deadline || 0)) last.push(w);
      else runs.push([w]);
    }
    return runs.flatMap(run => {
      const larges = shuffled(run.filter(w => w.size === 'wide')).map(w => w.id);
      const mediums = shuffled(run.filter(w => w.size !== 'wide')).map(w => w.id);
      const out = [];
      while (larges.length || mediums.length){
        if (larges.length) out.push(larges.shift());
        if (mediums.length) out.push(mediums.shift());
      }
      return out;
    });
  }
  // A folded forecast board is a corner of what-it's-like-out-right-now — which is exactly
  // what the today corner is. One of them goes: the board keeps its corner, the today card
  // yields, unless the household pinned it, which always wins.
  const dedupeFolded = placed => placed.some(w => w.id === 'local/forecast' && w.size === 'small')
    ? placed.filter(w => w.id !== 'local/weather' || w.pinned)
    : placed;
  class Scheduler {
    constructor(){ this.slots = new Map(); this.shelf = new Map(); this.rotation = new Map(); this.cornerCycles = new Map(); this.reasons = new Map(); }
    rotateCorners(items, now, rules){
      const assigned = new Set(), managed = new Set(), occupants = [];
      const available = new Map(items.map(w => [w.id,w]));
      const liveSlots = new Set();
      for (const rule of rules){
        const slot = rule?.slot;
        if (!SLOTS.includes(slot) || !Array.isArray(rule.widgets) || liveSlots.has(slot)) continue;
        liveSlots.add(slot);
        // a rotation he asked for takes turns among its own members, pinned or not (that's how his
        // pins share a corner when they outgrow the four); a widget placed there that isn't one of
        // them, or an alert, still has the corner
        const members = new Set(rule.widgets);
        const displaced = items.some(w => w.preferred === slot && !members.has(w.id) && (w.placed || w.tier === 'attention'));
        if (displaced) continue;
        const choices = [...members].flatMap(id => {
          const w = available.get(id);
          if (!w || w.tier === 'attention' || assigned.has(id)) return [];
          const small = w.size === 'small' ? {kind:w.kind,data:w.data} : smallForm(w.kind,w.data,now);
          return small ? [{...w,...small,size:'small',preferred:slot,placed:true,pinned:true}] : [];
        });
        if (!choices.length){ this.cornerCycles.delete(slot); continue; }
        for (const choice of choices){ managed.add(choice.id); assigned.add(choice.id); }
        const seconds = Math.max(5,Math.min(86400,Number(rule.seconds) || 30));
        const key = JSON.stringify([rule.widgets,seconds]);
        const before = this.cornerCycles.get(slot);
        let index = before?.key === key ? choices.findIndex(w => w.id === before.id) : -1;
        let at = before?.at ?? now;
        if (index < 0){ index = 0; at = now; }
        else if (now - at >= seconds * 1000){
          index = (index+1)%choices.length; at = now;
        }
        const current = choices[index];
        this.cornerCycles.set(slot,{key,id:current.id,at});
        occupants.push(current);
      }
      for (const slot of this.cornerCycles.keys()) if (!liveSlots.has(slot)) this.cornerCycles.delete(slot);
      return [...items.filter(w => !managed.has(w.id)), ...occupants];
    }
    select(items, now, rules = []){
      items = this.rotateCorners(items, now, rules);
      // the center: one widget he put there, the newest ask first; any other waits in a corner
      const central = items.filter(w => w.size === 'large');
      const inCenter = this.pick('center', central, now, 1);
      const centerWaits = central.filter(w => !inCenter.some(c => c.id === w.id)).flatMap(w => {
        const small = smallForm(w.kind, w.data, now);
        return small ? [{...w, ...small, size:'small', priority:-1}] : [];
      });
      items = [...items.filter(w => w.size !== 'large'), ...centerWaits];
      const shelf = items.filter(w => w.size === 'medium' || w.size === 'wide');
      const onShelf = this.pick('shelf', shelf, now, SHELF.length);
      // what the shelf can't hold right now waits in a free corner in its small form, below
      // the corners' own widgets (it moves back up when its turn on the shelf comes)
      const waiting = shelf.filter(w => !onShelf.some(c => c.id === w.id)).flatMap(w => {
        const small = smallForm(w.kind, w.data, now);
        return small ? [{...w, ...small, size:'small', priority:-1}] : [];
      });
      const corners = [...items.filter(w => !shelf.includes(w)), ...waiting];
      const inCorners = this.pick('corner', corners, now, SLOTS.length);
      // why each one left out isn't showing, for the screen report (and so her answer): "not
      // selected by scheduler" told nobody anything
      const name = w => `${w.id.split('/').pop()} (${w.size}${w.userPinned ? ', pinned' : ''})`;
      const taking = (ws, where) => ws.length ? `${ws.map(name).join(', ')} ${ws.length === 1 ? 'takes' : 'take'} ${where}` : 'nothing fits';
      this.reasons = new Map();
      for (const w of central) if (!inCenter.some(c => c.id === w.id))
        this.reasons.set(w.id, `the center holds ${inCenter.map(name).join(', ')}`);
      for (const w of shelf) if (!onShelf.some(c => c.id === w.id))
        this.reasons.set(w.id, `no room on the shelf: ${taking(onShelf, 'it')}`);
      for (const w of corners) if (!inCorners.some(c => c.id === w.id)){
        const full = `no free corner: ${taking(inCorners, 'all four')}`;
        this.reasons.set(w.id, this.reasons.has(w.id) ? `${this.reasons.get(w.id)}, and ${full}` : full);
      }
      const placed = [
        ...this.corners(inCorners),
        ...inCenter.map(w => ({...w, slot:CENTER})),
        ...this.placeShelf(onShelf)
      ];
      if (placed.some(w => w.id === 'local/forecast' && w.size === 'small')
        && placed.some(w => w.id === 'local/weather' && !w.pinned))
        this.reasons.set('local/weather', 'the folded forecast already shows it in a corner');
      return dedupeFolded(placed);
    }
    // Chooses what fits in `capacity` (corners: 1 each; shelf: medium 1, large 2), by tier, pins
    // first, then rotating the rest every dwell. A large widget with only half the shelf left
    // takes the half.
    pick(pool, items, now, capacity){
      const chosen = [];
      let used = 0;
      const units = w => w.size === 'wide' ? 2 : 1;
      const take = w => {
        const free = capacity - used;
        if (!free) return false;
        const fit = units(w) <= free ? w : {...w, size:'medium'};
        chosen.push(fit); used += units(fit);
        return true;
      };
      for (const tier of ['attention','activity','ambient']){
        const group = items.filter(w => w.tier === tier).sort(compare);
        const pinned = group.filter(w => w.pinned), rotating = group.filter(w => !w.pinned);
        for (const w of pinned) if (!take(w)) break;
        if (used >= capacity || !rotating.length) continue;
        // Rotation starts when this tier first has space, so an arrival gets a full dwell.
        const key = `${pool}/${tier}`;
        let r = this.rotation.get(key);
        const ids = rotating.map(w => w.id);
        if (!r || !r.visible.length || !r.visible.some(id => ids.includes(id))){
          r = {at:now, offset:0, visible:[], order:swept(rotating)};
        }
        if (now - r.at >= DWELL_MS){
          r.offset += Math.max(1, r.visible.length);
          // the sweep is spent: deal a freshly shuffled one over the current pool
          if (r.offset >= r.order.length){ r.order = swept(rotating); r.offset = 0; }
          r.at = now; r.visible = [];
        }
        // Preserve occupants during a dwell; data updates and new peers do not reshuffle them.
        const order = r.visible.length && now - r.at < DWELL_MS
          ? r.visible.map(id => rotating.find(w => w.id === id)).filter(Boolean) : [];
        for (let k = 0; k < r.order.length; k++){
          const w = rotating.find(x => x.id === r.order[(r.offset+k)%r.order.length]);
          if (w && !order.includes(w)) order.push(w);
        }
        // peers that arrived since the last shuffle join the back of this sweep
        for (const w of rotating) if (!r.order.includes(w.id) && !order.includes(w)) order.push(w);
        const shown = [];
        for (const w of order){ if (used >= capacity) break; if (take(w)) shown.push(w.id); }
        r.visible = shown; this.rotation.set(key,r);
      }
      return chosen;
    }
    // Keep surviving widgets in place. Preemption changes only the slots it needs.
    corners(chosen){
      const next = new Map();
      for (const w of chosen.filter(w=>w.placed).sort(compare)){
        if (!next.has(w.preferred)) next.set(w.preferred,w.id);
      }
      for (const slot of SLOTS){
        const old = this.slots.get(slot), w = chosen.find(w => w.id === old);
        if (w && !next.has(slot) && ![...next.values()].includes(w.id)) next.set(slot,w.id);
      }
      for (const w of chosen){
        if ([...next.values()].includes(w.id)) continue;
        const slot = !next.has(w.preferred) ? w.preferred : SLOTS.find(slot => !next.has(slot));
        next.set(slot,w.id);
      }
      this.slots = next;
      return SLOTS.flatMap(slot => {
        const w = chosen.find(w => w.id === next.get(slot));
        return w ? [{...w,slot}] : [];
      });
    }
    // One wide widget takes the whole shelf ('shelf'); medium ones keep the half they had (or the one
    // he named), except a lone list or note, which takes the whole of it too unless he named a half.
    placeShelf(chosen){
      const wide = chosen.find(w => w.size === 'wide');
      if (wide){ this.shelf = new Map([['shelf', wide.id]]); return [{...wide, slot:'shelf'}]; }
      // a list or note alone on the shelf spreads across it, so its rows aren't cut off at the halfway line
      const lone = chosen.length === 1 && !chosen[0].shelfSide && ['list', 'checklist', 'message', 'gauges'].includes(chosen[0].kind) ? chosen[0] : null;
      if (lone){ this.shelf = new Map([['shelf-left', lone.id]]); return [{...lone, slot:'shelf'}]; }
      const next = new Map();
      // his halves first, the newest ask winning a side two of them want
      for (const w of chosen.filter(w => w.shelfSide).sort(compare)) if (!next.has(w.shelfSide)) next.set(w.shelfSide, w.id);
      for (const slot of SHELF){
        if (next.has(slot)) continue;
        const w = chosen.find(w => w.id === this.shelf.get(slot));
        if (w && ![...next.values()].includes(w.id)) next.set(slot, w.id);
      }
      for (const w of chosen){
        if ([...next.values()].includes(w.id)) continue;
        const slot = SHELF.find(slot => !next.has(slot));
        if (slot) next.set(slot, w.id);
      }
      this.shelf = next;
      return SHELF.flatMap(slot => {
        const w = chosen.find(w => w.id === next.get(slot));
        return w ? [{...w, slot}] : [];
      });
    }
  }
  function nowPlayingLayout({top, bottom, textHeight, coverLimit, gap = 16}){
    const height = Math.max(0, bottom - top);
    const text = Math.min(textHeight, height);
    const cover = Math.max(0, Math.min(coverLimit, height - text - gap));
    const separation = cover > 0 ? gap : 0;
    const artY = top + (height - cover - separation - text) / 2;
    return {artY, cover, textY:artY + cover + separation, textHeight:text};
  }
  const api = {TIERS,SLOTS,SHELF,CENTER,CENTER_KINDS,SHELF_SCENES,ROW_MS,SIZES,DEFAULT_SIZE,EXTERNAL_KINDS,DWELL_MS,candidates,smallForm,Scheduler,countdownText,wrapText,catalog,layoutSlots,nowPlayingLayout};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.GlassWidgets = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);
