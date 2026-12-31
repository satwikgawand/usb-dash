import test from 'node:test';
import assert from 'node:assert/strict';
import { THEMES } from '../tools/fake.mjs';
import { cmd, ev, load, tapAt, taps } from './browser.mjs';

test('taps send one numbered ID each', async () => {
  await load('normal');
  taps.length = 0;
  for (const s of ['[data-id="music.next"]', '#agents .needs', '#spaces button:nth-child(3)']) await tapAt(s);
  assert.deepEqual(taps.map((t) => [t.id, t.n]), [['music.next', 1], ['agent:a1', 2], ['ws:3', 3]]);
  assert.equal(new Set(taps.map((t) => t.s)).size, 1);
});

test('names and song titles cannot add HTML', async () => {
  await load('normal');
  const x = '"><img src=x onerror="window.bad=1"><b>';
  await ev(`Dash.update(${JSON.stringify({ agents: [{ id: x, name: x, doing: x, state: 'done' }], music: { title: x, artist: x, player: x, playing: true, pos: 1, len: 2, vol: 3 }, macros: [{ id: x, label: x, icon: 'constructor' }], ws: { active: 1, list: [x] }, cover: 'x);background:red' })})`);
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(await ev('document.querySelectorAll("#dash img").length + (window.bad || 0)'), 0);
});

test('an update does not swap the button under a finger', async () => {
  await load('normal');
  taps.length = 0;
  const [x, y] = await ev('(function(){var r=document.querySelector("#agents button").getBoundingClientRect();return [r.left+50,r.top+30]})()');
  await cmd('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  await ev('Dash.update({agents:[{id:"zz",name:"new",doing:"",state:"needs"}]})');
  await cmd('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(taps.map((t) => t.id), ['agent:a1']);
  assert.equal(await ev('document.querySelector("#agents button").getAttribute("data-id")'), 'agent:zz');
});

test('idle clock: hidden when an agent needs you, a tap closes it', async () => {
  const hidden = () => ev('document.getElementById("idle").classList.contains("hide")');
  await load('idleNeeds');
  assert.equal(await hidden(), true);
  await load('idle');
  assert.equal(await hidden(), false);
  await tapAt('#idle');
  assert.equal(await hidden(), true);
});

test('8 agents are split into pages, and a new question returns to the first', async () => {
  await load('manyAgents');
  assert.equal(await ev('document.querySelectorAll("#agents .arow, #agents .more").length'), 6);
  await tapAt('#agents .more');
  assert.equal(await ev('document.querySelector("#agents button").getAttribute("data-id")'), 'agent:a6');
});

test('a theme change puts real colors in the stylesheet', async () => {
  await load('normal');
  await ev(`Dash.update(${JSON.stringify({ theme: { ...THEMES.gruvbox, accent: 'red;}*{display:none' } })})`);
  const css = await ev('document.getElementById("css").textContent');
  assert.ok(!/var\(|undefined|display:none/.test(css));
  assert.equal(await ev('getComputedStyle(document.querySelector("#songBox")).borderTopColor'), 'rgb(102, 92, 84)');
  assert.equal(await ev('getComputedStyle(document.body).backgroundColor'), 'rgb(40, 40, 40)');
});

test('a photo on the idle screen, and only a real JPEG', async () => {
  await load('idle');
  await ev(`Dash.update(${JSON.stringify({ photo: (await import('node:fs')).readFileSync(new URL('./cover.jpg', import.meta.url)).toString('base64').replace(/^/, 'data:image/jpeg;base64,') })})`);
  assert.equal(await ev('document.getElementById("idle").className'), 'over pic');
  const r = await ev('(function(){var a=document.getElementById("idleClock").getBoundingClientRect(),b=document.getElementById("idleDate").getBoundingClientRect();return [a.top,a.bottom,b.top,b.bottom]})()');
  assert.ok(r[0] > 500 && r[1] <= r[2] + 1 && r[3] <= 768, r.join());
  await ev('Dash.update({photo:"x);color:red"})');
  assert.equal(await ev('document.getElementById("idle").style.backgroundImage'), 'none');
});

test('changing the screen tells the laptop that the iPad is in use', async () => {
  await load('normal');
  taps.length = 0;
  await tapAt('[data-nav="apps"]');
  assert.deepEqual(taps.map((t) => t.id), ['nav.apps']);
});

test('macros have pages, and the quick keys stay the first four', async () => {
  await load('normal');
  await ev('Dash.show("apps")');
  taps.length = 0;
  await tapAt('[data-macros="1"]');
  await tapAt('#macros button:last-child');
  assert.deepEqual(taps.map((t) => t.id), ['macro:text']);
  assert.equal(await ev('document.querySelectorAll("#quick button").length'), 4);
  await ev('Dash.update({macros:[{id:"a",label:"A",icon:"app"}]})');
  assert.equal(await ev('document.querySelectorAll("#macros button").length + document.querySelectorAll("#macroPages button").length'), 1);
});

test('buttons light up while the thing is on', async () => {
  await load('normal');
  const lit = () => ev('[].map.call(document.querySelectorAll("#quick .fill, #macros .fill"), function (b) { return b.getAttribute("data-id") + b.textContent; }).join()');
  await ev('Dash.update({lit:["mic"]})');
  assert.equal(await lit(), 'macro:mic,macro:micMute micOn');
  await ev('Dash.update({lit:[]})');
  assert.equal(await lit(), '');
});

test('no label of the default macros is cut, also when it is on', async () => {
  await load('normal');
  await ev('Dash.show("apps"); Dash.update({lit: ["terminal","browser","screenshot","mic","claude","claude-code","files","lock","theme","menu","night","quiet","awake","record","color","text","clipboard","image"]})');
  for (const page of [0, 1, 2]) {
    await tapAt(`[data-macros="${page}"]`);
    assert.equal(await ev('[].filter.call(document.querySelectorAll("#macros .cut"), function (e) { return e.scrollWidth > e.clientWidth; }).map(function (e) { return e.textContent; }).join()'), '');
  }
});

test('the System screen asks for its numbers, shows them, and copes without a GPU', async () => {
  await load('normal');
  taps.length = 0;
  await tapAt('[data-nav="system"]');
  assert.deepEqual(taps.map((t) => t.id), ['nav.system']);
  const see = (id) => ev(`(function () { var e = document.getElementById("${id}"); return [e.querySelector(".big").textContent, e.querySelector(".more").textContent, e.querySelectorAll(".on").length, e.classList.contains("high")].join("|"); })()`);
  assert.equal(await see('cpu'), '--|Measuring|0|false');
  await ev('Dash.update({stats: {cpu: {pct: 7, temp: null}, gpu: null, ram: {pct: 95, used: 7, total: 7.3}, disk: {pct: 0, free: 9, total: 9}}})');
  assert.deepEqual([await see('cpu'), await see('gpu'), await see('ram'), await see('disk')], ['7%||1|false', '--|No numbers for this one|0|false', '95%|7 of 7.3 GB used|19|true', '0%|9 of 9 GB free|0|false']);
});
