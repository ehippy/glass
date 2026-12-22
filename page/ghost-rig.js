'use strict';

// Approximate speech gestures from the timed caption. The audio envelope
// controls the jaw; consonant closures and lip rounding anticipate the beat.
let ghostLine = null;
function ghostSpeech(text,ms,now){
  const units = String(text).toLowerCase().match(/th|sh|ch|ee|oo|ou|ow|[a-z]|[,.:!?]/g);
  ghostLine = units && ms>0 ? {units,ms,now} : null;
}
function ghostMouth(now,voice,demo){
  let unit = '';
  if (demo) unit = 'welcome back'.charAt(Math.floor(now/105)%12);
  else if (ghostLine){
    const {units,ms,now:start} = ghostLine;
    unit = units[Math.floor((now-start+35)*units.length/ms)] || '';
  }
  const round = /^(oo|o|u|ou|ow|w|sh|ch)$/.test(unit);
  const spread = /^(ee|e|i|s|z)$/.test(unit);
  const seal = /^[mbp]$/.test(unit);
  return [seal ? 0 : voice*(spread ? 0.48 : round ? 0.7 : 1),
          round ? voice : 0, spread ? voice : 0, seal ? 1 : 0];
}
