import test from 'node:test';
import assert from 'node:assert/strict';
import { ev, load, tapAt, taps } from './browser.mjs';

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const hidden = () => ev('document.getElementById("ask").classList.contains("hide")');
const allow = () => ev('!!document.querySelector("[data-id^=\'ask.allow\']")');
const ask = (more) => ev(`Dash.update(${JSON.stringify({ ask: { id: 'q', agent: 'a1', name: 'n', what: 'w', folder: '/f', text: 'ls', whole: true, left: 20, ...more } })})`);

test('a question covers the dash, ignores an early tap, and is answered once', async () => {
  await load('normal');
  await ask({ text: '<img src=x>\nrm -rf x' });
  assert.equal(await ev('document.getElementById("askText").textContent'), '<img src=x>\nrm -rf x');
  taps.length = 0;
  await tapAt('[data-id="ask.allow:q"]');
  assert.deepEqual([taps.length, await hidden()], [0, false]);
  await wait(850);
  await tapAt('[data-id="ask.allow:q"]');
  assert.deepEqual([taps.map((t) => t.id), await hidden()], [['ask.allow:q'], true]);
  await ask({ id: 'q2' });
  await tapAt('[data-id="ask.deny:q2"]'); // a new question waits again
  assert.deepEqual([taps.length, await hidden()], [1, false]);
  await ev('Dash.update({ask:null})');
  assert.equal(await hidden(), true);
});

test('no Allow without the full text on the screen', async () => {
  await load('normal');
  await ask({});
  assert.equal(await allow(), true);
  await ask({ id: 'b', text: 'x\n'.repeat(60) });
  assert.equal(await allow(), false);
  await ask({ id: 'c', text: 'y'.repeat(2990) });
  assert.equal(await allow(), false);
  await ask({ id: 'd', whole: false });
  assert.equal(await allow(), false);
});

test('a question shows over the idle clock', async () => {
  await load('idle');
  await ask({});
  assert.equal(await ev('var r=document.getElementById("askText").getBoundingClientRect(); document.elementFromPoint(r.left+9,r.top+9).id'), 'askText');
});

test('agent output stays at the end, scrolls, and leaves with Home', async () => {
  const tap = await load('normal');
  taps.length = 0;
  await tapAt('[data-id="view:a1"]');
  await tap('view:a1');
  const gap = () => ev('(function(){var b=document.getElementById("viewText");return Math.round(b.scrollHeight-b.clientHeight-b.scrollTop)})()');
  assert.ok(await gap() < 3);
  await tapAt('[data-scroll="-1"]');
  const up = await gap();
  assert.ok(up > 200, String(up));
  await tap('view:a1');
  assert.equal(await gap(), up);
  await tapAt('[data-nav="home"]');
  assert.deepEqual(taps.map((t) => t.id), ['view:a1', 'nav.home']);
});

test('a text screen asks again when the laptop forgot it', async () => {
  await load('normal');
  await tapAt('[data-nav="term"]');
  taps.length = 0;
  for (let i = 0; i < 4; i++) { await wait(1000); await ev('Dash.update({view:null})'); }
  assert.deepEqual([...new Set(taps.map((t) => t.id))], ['nav.term']);
});
