'use strict';
// Last: back to the scene from before a reload, then the first frame.
// The page is these files in order (see pixels.html), sharing one scope as one script did.

// come back to the scene we were on before a reload
try {
  const s = +sessionStorage.getItem('mirror.scene');
  if (s > 0 && s < SEQ.length){ si = s; cur = SEQ[si]; }
} catch (e) {}

if (Q.get('scene') === 'ghost'){
  cur = 'ghost'; auto = false;
}
resize();
requestAnimationFrame(frame);
