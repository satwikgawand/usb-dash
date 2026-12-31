// Shared by the browser tests: starts headless Chromium with the built page.
import { before, after } from 'node:test';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createFake } from '../tools/fake.mjs';

const page = new URL('../page/dist/dash.html', import.meta.url).href;
const cover = 'data:image/jpeg;base64,' + readFileSync(new URL('./cover.jpg', import.meta.url)).toString('base64');
let chrome, dir, ws, id = 0;
const wait = new Map();
export const taps = [];
const raw = (method, params = {}, sessionId) => new Promise((res, rej) => { const n = ++id; wait.set(n, { res, rej }); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
let sid;
export const cmd = (method, params) => raw(method, params, sid);
export const ev = async (expression) => { const r = await cmd('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails.exception)); return r.result.value; };

before(async () => {
  dir = mkdtempSync(join(tmpdir(), 'dash-test-'));
  chrome = spawn('chromium', ['--headless=new', '--disable-gpu', '--no-first-run', '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((res, rej) => { let b = ''; chrome.stderr.on('data', (d) => { b += d; const m = b.match(/ws:\/\/\S+/); if (m) res(m[0]); }); chrome.on('exit', () => rej(new Error('chromium stopped: ' + b))); setTimeout(() => rej(new Error('chromium did not start')), 15000).unref(); });
  ws = new WebSocket(url);
  await new Promise((r) => { ws.onopen = r; });
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.method === 'Runtime.consoleAPICalled') { const t = m.params.args[0]?.value; if (String(t).startsWith('DASH:')) taps.push(JSON.parse(t.slice(5))); } const w = wait.get(m.id); if (w) { wait.delete(m.id); m.error ? w.rej(new Error(m.error.message)) : w.res(m.result); } };
  const { targetId } = await raw('Target.createTarget', { url: 'about:blank' });
  sid = (await raw('Target.attachToTarget', { targetId, flatten: true })).sessionId;
  await cmd('Runtime.enable', {});
  await cmd('Emulation.setDeviceMetricsOverride', { width: 1024, height: 768, deviceScaleFactor: 1, mobile: false });
  await cmd('Emulation.setTouchEmulationEnabled', { enabled: true });
});
after(async () => { ws?.close(); if (chrome) { const gone = new Promise((r) => chrome.on('exit', r)); chrome.kill(); await gone; } if (dir) rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); });

export async function load(scene) {
  await cmd('Page.navigate', { url: page });
  for (let i = 0; !(await ev('!!window.Dash && document.readyState === "complete"').catch(() => false)); i++) { if (i > 100) throw new Error('page did not load'); await new Promise((r) => setTimeout(r, 20)); }
  const out = [];
  const fake = createFake((p) => out.push(p), cover);
  fake.theme('hackerman'); fake.scenario(scene);
  for (const p of out) await ev(`Dash.update(${JSON.stringify(p)})`);
  return async (id) => { out.length = 0; fake.tap(id); for (const p of out) await ev(`Dash.update(${JSON.stringify(p)})`); };
}
export const tapAt = async (sel) => {
  const [x, y] = await ev(`(function(){var r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2]})()`);
  await cmd('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  await cmd('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await new Promise((r) => setTimeout(r, 30));
};
