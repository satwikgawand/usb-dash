// Chromium is not iOS 9 Safari: tools/push.mjs --shot checks the real thing.
import test from 'node:test';
import assert from 'node:assert/strict';
import { SCENARIOS } from '../tools/fake.mjs';
import { problems } from './fits.mjs';

test('every scene and screen fits, with 64 px buttons and 20 px text', async () => {
  assert.deepEqual(await problems(Object.keys(SCENARIOS)), []);
});
