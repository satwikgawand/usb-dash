import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { cmd, ev, load, tapAt, taps } from './browser.mjs';

test('after an update in place, nothing of the old page is left', async () => {
  await load('normal');
  // The same way src/device/inspector.rs puts a new version on a page that is open and online.
  const html = readFileSync(new URL('../page/dist/dash.html', import.meta.url), 'utf8');
  await cmd('Runtime.evaluate', { expression: `window.oldRun = Dash.run; document.open(); document.write(${JSON.stringify(html)}); document.close(); 1` });
  for (let i = 0; i < 50 && !(await ev('!!window.Dash && Dash.run !== window.oldRun')); i++) await new Promise((r) => setTimeout(r, 20));
  for (let i = 0; i < 8; i++) { await ev('Dash.ping()'); await new Promise((r) => setTimeout(r, 1000)); }
  assert.equal(await ev('document.getElementById("off").classList.contains("hide")'), true, 'the old timer shows "disconnected"');
  taps.length = 0;
  await tapAt('[data-id="focus.start.25"]');
  assert.equal(taps.length, 1);
});
