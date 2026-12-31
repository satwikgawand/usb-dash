// Opens scenes at one screen size and checks that everything fits. Used by layout.test.mjs and sizes.test.mjs.
// SHOTS=dir also saves pictures.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cmd, ev, load, tapAt } from './browser.mjs';

/* Button sizes are in the page's own pixels, before the zoom. */
const CHECK = `(function () {
  var bad = [], k = Math.min(innerWidth / 1024, innerHeight / 768), all = document.querySelectorAll('#dash *'), i, e, r, j, n, a, b, vis = [];
  function name(e) { return e.tagName + '.' + (e.getAttribute('class') || '') + ' ' + (e.getAttribute('data-id') || e.textContent.slice(0, 20)); }
  var cover = document.querySelector('.over:not(.hide)');
  for (i = 0; i < all.length; i++) {
    e = all[i]; r = e.getBoundingClientRect();
    if (!r.width || !r.height || e.closest('svg')) continue;
    if (cover && !cover.contains(e)) continue;
    if (r.left < -0.5 || r.top < -0.5 || r.right > innerWidth + 0.5 || r.bottom > innerHeight + 0.5) bad.push('outside the screen: ' + name(e));
    if (e.tagName === 'BUTTON') { vis.push(e); if (Math.min(r.width, r.height) / k < 63.99) bad.push('small button ' + Math.round(r.width) + 'x' + Math.round(r.height) + ': ' + name(e)); }
    if (parseFloat(getComputedStyle(e).fontSize) < 20) bad.push('small text: ' + name(e));
    /* .big has a line height below the font's own, so its box reports extra height with nothing cut */
    if (!e.classList.contains('cut') && !e.classList.contains('mono') && (e.scrollWidth > e.clientWidth + 1 || (e.scrollHeight > e.clientHeight + 1 && !e.classList.contains('big'))) && e.clientWidth) bad.push('overflow ' + e.scrollWidth + 'x' + e.scrollHeight + ' in ' + e.clientWidth + 'x' + e.clientHeight + ': ' + name(e));
  }
  for (j = 0; j < vis.length; j++) for (n = j + 1; n < vis.length; n++) {
    a = vis[j].getBoundingClientRect(); b = vis[n].getBoundingClientRect();
    if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) bad.push('overlap: ' + name(vis[j]) + ' / ' + name(vis[n]));
  }
  return bad;
})()`;

const SCREENS = ['home', 'music', 'apps', 'apps2', 'apps3', 'timer', 'agent', 'term', 'system'];

export async function problems(scenes, width = 1024, height = 768) {
  const shots = process.env.SHOTS, bad = [], size = width === 1024 && height === 768 ? '' : `${width}x${height}-`;
  if (shots) mkdirSync(shots, { recursive: true });
  await cmd('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  for (const scene of scenes) {
    const tap = await load(scene);
    for (const screen of ['normal', 'noMusic'].includes(scene) ? SCREENS : ['home']) {
      const page = /^apps(\d)$/.exec(screen)?.[1];
      if (page && scene !== 'normal') continue;
      await ev(`Dash.show('${screen.replace(/\d/, '')}')`);
      if (page) await tapAt(`[data-macros="${page - 1}"]`);
      if (screen === 'agent') await tap('view:a1');
      if (['term', 'system'].includes(screen)) await tap('nav.' + screen);
      for (const b of await ev(CHECK)) bad.push(`${size}${scene}/${screen}: ${b}`);
      if (shots) writeFileSync(join(shots, `${size}${scene}-${screen}.png`), Buffer.from((await cmd('Page.captureScreenshot', {})).data, 'base64'));
    }
  }
  return bad;
}
