// Opens every scene in headless Chromium and checks sizes and behavior.
// SHOTS=dir also saves pictures. Chromium is not iOS 9 Safari: tools/push.mjs --shot checks the real thing.
import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { SCENARIOS } from '../tools/fake.mjs';
import { cmd, ev, load, tapAt } from './browser.mjs';

const CHECK = `(function () {
  var bad = [], all = document.querySelectorAll('#dash *'), i, e, r, j, k, a, b, vis = [];
  function name(e) { return e.tagName + '.' + (e.getAttribute('class') || '') + ' ' + (e.getAttribute('data-id') || e.textContent.slice(0, 20)); }
  var cover = document.querySelector('.over:not(.hide)');
  for (i = 0; i < all.length; i++) {
    e = all[i]; r = e.getBoundingClientRect();
    if (!r.width || !r.height || e.closest('svg')) continue;
    if (cover && !cover.contains(e)) continue;
    if (r.left < -0.5 || r.top < -0.5 || r.right > 1024.5 || r.bottom > 768.5) bad.push('outside the screen: ' + name(e));
    if (e.tagName === 'BUTTON') { vis.push(e); if (Math.min(r.width, r.height) < 64) bad.push('small button ' + Math.round(r.width) + 'x' + Math.round(r.height) + ': ' + name(e)); }
    if (parseFloat(getComputedStyle(e).fontSize) < 20) bad.push('small text: ' + name(e));
    /* .big has a line height below the font's own, so its box reports extra height with nothing cut */
    if (!e.classList.contains('cut') && !e.classList.contains('mono') && (e.scrollWidth > e.clientWidth + 1 || (e.scrollHeight > e.clientHeight + 1 && !e.classList.contains('big'))) && e.clientWidth) bad.push('overflow ' + e.scrollWidth + 'x' + e.scrollHeight + ' in ' + e.clientWidth + 'x' + e.clientHeight + ': ' + name(e));
  }
  for (j = 0; j < vis.length; j++) for (k = j + 1; k < vis.length; k++) {
    a = vis[j].getBoundingClientRect(); b = vis[k].getBoundingClientRect();
    if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) bad.push('overlap: ' + name(vis[j]) + ' / ' + name(vis[k]));
  }
  return bad;
})()`;

test('every scene and screen fits, with 64 px buttons and 20 px text', async () => {
  const shots = process.env.SHOTS;
  if (shots) mkdirSync(shots, { recursive: true });
  const bad = [];
  for (const scene of Object.keys(SCENARIOS)) {
    const tap = await load(scene);
    for (const screen of ['normal', 'noMusic'].includes(scene) ? ['home', 'music', 'apps', 'apps2', 'timer', 'agent', 'term'] : ['home']) {
      await ev(`Dash.show('${screen.replace('2', '')}')`);
      if (screen === 'apps2' && scene === 'normal') await tapAt('[data-macros="1"]');
      if (screen === 'agent') await tap('view:a1');
      if (screen === 'term') await tap('nav.term');
      for (const b of await ev(CHECK)) bad.push(`${scene}/${screen}: ${b}`);
      if (shots) writeFileSync(join(shots, `${scene}-${screen}.png`), Buffer.from((await cmd('Page.captureScreenshot', {})).data, 'base64'));
    }
  }
  assert.deepEqual(bad, []);
});
