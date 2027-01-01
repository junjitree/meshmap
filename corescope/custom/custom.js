/* Loaded right after CoreScope's hash-color.js and before live.js. */
(function () {
  'use strict';

  // One color per packet, taken in turn from a fixed palette of equally bright
  // hues (OKLCH lightness 0.8, chroma 0.11), so neighbouring
  // events never share one. CoreScope's own version derives the color from the
  // packet hash, which can land two events in a row on near-identical hues.
  var PALETTE = ['#71C9FA', '#E5B568', '#81D39F', '#EEA2D4', '#57D4D4', '#FDA19A', '#C8AEFA', '#B4C875'];
  var OUTLINE = '#17191D';
  var NO_HASH = '#9BA1A5';
  var REMEMBERED = 2000;
  var assigned = new Map();
  var next = 0;

  function colorFor(hash) {
    if (!hash) return NO_HASH;
    var color = assigned.get(hash);
    if (!color) {
      color = PALETTE[next++ % PALETTE.length];
      assigned.set(hash, color);
      if (assigned.size > REMEMBERED) assigned.delete(assigned.keys().next().value);
    }
    return color;
  }

  window.HashColor = { hashToHsl: colorFor, hashToOutline: function () { return OUTLINE; } };

  // The design has no heat layer. Start with it off, but keep a visitor's own
  // choice from the map settings.
  try {
    if (localStorage.getItem('meshcore-live-heatmap') === null) localStorage.setItem('meshcore-live-heatmap', 'false');
  } catch (e) {
    console.warn('[custom] storage unavailable, heat layer keeps its default', e);
  }
})();
