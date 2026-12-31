// Shows the page on the iPad with fake data.
// Usage: node tools/push.mjs [--scene name] [--theme name] [--screen name] [--shot file.png] [--seconds n]
// Needs tools/proxy-watch.sh running and the Dash icon open on the iPad.
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { createFake } from './fake.mjs';

const { values: o } = parseArgs({ options: {
  scene: { type: 'string', default: 'normal' }, theme: { type: 'string', default: 'hackerman' }, dock: { type: 'string', default: 'left' },
  screen: { type: 'string', default: 'home' }, shot: { type: 'string' }, seconds: { type: 'string', default: '0' }, wait: { type: 'string', default: '0' },
} });
const page = readFileSync(new URL('../page/dist/dash.html', import.meta.url), 'utf8');
const cover = 'data:image/jpeg;base64,' + readFileSync(new URL('../test/cover.jpg', import.meta.url)).toString('base64');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function open(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const wait = new Map();
    let id = 0;
    const link = { ws, open: true, onTap: () => {}, onError: () => {} };
    link.send = (method, params = {}, ms = 4000) => new Promise((res, rej) => {
      if (!link.open) { rej(new Error('link closed')); return; }
      const n = ++id;
      wait.set(n, { res, rej, t: setTimeout(() => { wait.delete(n); rej(new Error(`${method} timed out`)); }, ms) });
      ws.send(JSON.stringify({ id: n, method, params }));
    });
    link.eval = async (expression, ms) => {
      const r = await link.send('Runtime.evaluate', { expression, returnByValue: true }, ms);
      if (r.error || r.result.wasThrown) throw new Error('iPad: ' + JSON.stringify(r.error || r.result.result));
      return r.result.result.value;
    };
    ws.onopen = () => resolve(link);
    ws.onerror = () => reject(new Error('cannot connect'));
    ws.onclose = () => { link.open = false; for (const w of wait.values()) { clearTimeout(w.t); w.rej(new Error('link closed')); } wait.clear(); };
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      const w = wait.get(m.id);
      if (w) { wait.delete(m.id); clearTimeout(w.t); w.res(m); return; }
      const c = m.method === 'Console.messageAdded' && m.params.message;
      if (!c) return;
      if (String(c.text).startsWith('DASH:')) link.onTap(JSON.parse(c.text.slice(5)));
      else if (c.level === 'error') link.onError(c.text);
    };
  });
}

async function findDash() {
  const tabs = await (await fetch('http://127.0.0.1:9222/json', { signal: AbortSignal.timeout(2000) })).json();
  // Ask all pages at once: a Safari tab in the background never answers.
  const tries = tabs.filter((t) => t.webSocketDebuggerUrl).map(async (t) => {
    const link = await open(t.webSocketDebuggerUrl);
    if (await link.eval('!!navigator.standalone', 2000).catch(() => false)) return link;
    link.ws.close();
    throw new Error('not the Dash page');
  });
  return Promise.any(tries);
}

async function run() {
  const link = await findDash();
  const t = performance.now();
  await link.eval(`document.open();document.write(${JSON.stringify(page).replace(/\u2028|\u2029/g, '')});document.close();1`, 8000);
  for (let i = 0; !(await link.eval('!!window.Dash')); i++) { if (i > 20) throw new Error('the page did not start'); await sleep(100); }
  const runId = await link.eval('Dash.run');
  let floor = await link.eval('Dash.seq()');
  link.onError = (m) => console.log('page error:', m);
  link.onTap = (m) => {
    if (!live || m.s !== runId || m.n <= floor) return; // old taps come again after a reconnect
    floor = m.n;
    console.log('tap:', m.id);
    fake.tap(m.id);
  };
  let live = false;
  await link.send('Console.enable');
  live = true;
  const fake = createFake((p) => { link.eval(`Dash.update(${JSON.stringify(p)})`).catch(() => {}); }, cover);
  fake.theme(o.theme); fake.dock(o.dock); fake.scenario(o.scene);
  await link.eval(`Dash.show(${JSON.stringify(o.screen)})`);
  console.log(`page running on the iPad after ${Math.round(performance.now() - t)} ms`);
  if (o.shot) {
    await sleep(Number(o.wait));
    await sleep(o.scene === 'offline' ? 7500 : 500); // offline shows after 6 s of silence
    const size = JSON.parse(await link.eval('JSON.stringify([innerWidth,innerHeight])'));
    const r = await link.send('Page.snapshotRect', { x: 0, y: 0, width: size[0], height: size[1], coordinateSystem: 'Viewport' }, 15000);
    if (r.error) console.log('no screenshot:', JSON.stringify(r.error));
    else { writeFileSync(o.shot, Buffer.from(r.result.dataURL.split(',')[1], 'base64')); console.log('saved', o.shot); }
  }
  const end = Number(o.seconds) ? Date.now() + Number(o.seconds) * 1000 : Infinity;
  while (link.open && Date.now() < end) { fake.tick(); await sleep(1000); }
  if (link.open) { link.ws.close(); return true; }
  return false;
}

let said = '';
while (true) {
  try { if (await run()) process.exit(0); console.log('link lost'); said = ''; } catch (e) {
    const why = e instanceof AggregateError || e.message === 'fetch failed' ? 'open the Dash icon on the iPad' : e.message;
    if (why !== said) { console.log('waiting:', why); said = why; }
  }
  await sleep(1000);
}
