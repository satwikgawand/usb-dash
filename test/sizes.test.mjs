import test from 'node:test';
import assert from 'node:assert/strict';
import { ev } from './browser.mjs';
import { problems } from './fits.mjs';

// A wide tablet, a full HD screen, an old small tablet, and two held upright.
for (const [w, h] of [[1280, 800], [1920, 1080], [960, 600], [800, 1280], [768, 1024]]) {
  test(`the dash fills and fits a screen of ${w} x ${h}`, async () => {
    assert.deepEqual(await problems(['normal', 'noMusic', 'manyAgents', 'ask', 'idle'], w, h), []);
    const r = await ev('(function () { var r = document.getElementById("dash").getBoundingClientRect(); return [r.left, r.top, innerWidth - r.right, innerHeight - r.bottom]; })()');
    assert.ok(r.every((gap) => Math.abs(gap) < 2), `gaps: ${r}`);
  });
}
