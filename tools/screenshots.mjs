// Pictures of every screen for sharing, taken on the real iPad with sample data, so nothing
// private is in them: tools/screenshots.sh
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createFake, THEMES } from './fake.mjs';

const root = new URL('..', import.meta.url);
const page = readFileSync(new URL('page/dist/dash.html', root), 'utf8');
const cover = 'data:image/jpeg;base64,' + readFileSync(new URL('test/cover.jpg', root)).toString('base64');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const OUT = new URL('screenshots/', root);
mkdirSync(OUT, { recursive: true });

async function connect() {
  const tabs = await (await fetch('http://127.0.0.1:9222/json', { signal: AbortSignal.timeout(2000) })).json();
  const tab = tabs.find((t) => t.url.startsWith('data:text/html') && t.url.includes('%3Ctitle%3EDash%3C%2Ftitle%3E') && t.webSocketDebuggerUrl);
  if (!tab) throw new Error('the Dash page is not listed yet');
  const ws = new WebSocket(tab.webSocketDebuggerUrl), wait = new Map();
  let id = 0;
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = () => rej(new Error('cannot connect')); });
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id); };
  const send = (method, params) => new Promise((res, rej) => { wait.set(++id, res); ws.send(JSON.stringify({ id, method, params })); setTimeout(() => rej(new Error(`${method}: no answer`)), 9000).unref(); });
  return { send, ev: async (expression) => { const r = await send('Runtime.evaluate', { expression, returnByValue: true }); if (r.error || r.result.wasThrown) throw new Error(JSON.stringify(r)); return r.result.result.value; } };
}
let ipad;
for (let i = 0; !ipad; i++) { try { ipad = await connect(); } catch (e) { if (i > 40) throw e; await sleep(500); } }
await ipad.ev(`document.open();document.write(${JSON.stringify(page)});document.close();1`);
for (let i = 0; !(await ipad.ev('!!window.Dash')); i++) { if (i > 40) throw new Error('the page did not start'); await sleep(100); }

const update = (p) => ipad.ev(`Dash.update(${JSON.stringify(p)});1`);
const press = (sel) => ipad.ev(`document.querySelector(${JSON.stringify(sel)}).click();1`);
async function scene({ name, theme = 'hackerman', base = 'normal', screen = 'home', more = {}, then }) {
  const out = [];
  const fake = createFake((p) => out.push(p), cover);
  fake.scenario(base);
  await update({ ask: null, idle: false, photo: null });
  await update(Object.assign({}, ...out, { theme: THEMES[theme], lit: ['mic'] }, more));
  await ipad.ev(`Dash.show('${screen}');1`);
  if (then) await then();
  await sleep(1100); // the buttons of a question need a moment
  await ipad.ev('Dash.ping();1');
  const r = await ipad.send('Page.snapshotRect', { x: 0, y: 0, width: 1024, height: 768, coordinateSystem: 'Viewport' });
  writeFileSync(new URL(`${name}.png`, OUT), Buffer.from(r.result.dataURL.split(',')[1], 'base64'));
  console.log(name);
}
const agent = ['I found the slow part. Every page load read the whole config again.', '> Read config.ts', '> Edited config.ts', 'The config is now read once and kept until the file changes.', '> Ran npm test', 'All 42 tests pass. The start page now loads in 80 ms instead of 610 ms.\n\nDo you want me to do the same for the settings page?'].join('\n\n');
const term = ['~/code/website $ git status', 'On branch main', 'nothing to commit, working tree clean', '', '~/code/website $ npm run dev', '', '  Local:   http://localhost:3000', '  Ready in 412 ms', '', ' GET / 200 in 38 ms', ' GET /music 200 in 21 ms'].join('\n');

await scene({ name: '01-home' });
await scene({ name: '02-allow-or-deny', base: 'ask' });
await scene({ name: '03-agent-output', screen: 'agent', more: {}, then: () => update({ view: { kind: 'agent', id: 'a2', title: 'website', text: agent, tabs: [] } }) });
await scene({ name: '04-music', screen: 'music' });
await scene({ name: '05-macros', screen: 'apps', then: () => press('[data-macros="0"]') });
await scene({ name: '06-macros-lights', screen: 'apps', more: { lit: ['mic', 'night', 'awake'] }, then: () => press('[data-macros="1"]') });
await scene({ name: '07-timer', screen: 'timer', more: { focus: { left: 1122, total: 1500, state: 'run' } } });
await scene({ name: '08-term', screen: 'term', then: () => update({ view: { kind: 'term', id: '', title: 'Term', text: term, tabs: [['@1', '1 website', true], ['@2', '2 notes', false], ['@3', '3 btop', false]].map(([id, label, on]) => ({ id, label, on })) } }) });
await scene({ name: '12-system', screen: 'system', more: { stats: { cpu: { pct: 23, temp: 54 }, gpu: { pct: 12, mhz: 450 }, ram: { pct: 58, used: 9.2, total: 15.9 }, disk: { pct: 64, free: 168, total: 467 } } } });
await scene({ name: '09-idle-clock', base: 'idle' });
await scene({ name: '10-home-tokyo-night', theme: 'tokyo-night' });
await scene({ name: '11-home-gruvbox', theme: 'gruvbox' });
process.exit(0);
