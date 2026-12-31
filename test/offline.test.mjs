import test from 'node:test';
import assert from 'node:assert/strict';
import { ev, load, tapAt, taps } from './browser.mjs';

test('silence shows the disconnected screen, and taps then send nothing', async () => {
  await load('normal');
  const off = () => ev('!document.getElementById("off").classList.contains("hide")');
  assert.equal(await off(), false);
  await new Promise((r) => setTimeout(r, 7500));
  assert.equal(await off(), true);
  taps.length = 0;
  await tapAt('[data-id="music.next"]');
  assert.equal(taps.length, 0);
  await ev('Dash.ping()');
  assert.equal(await off(), false);
});
