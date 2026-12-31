// The whole way with a test device: the real service, an adapter, and a headless Chromium as the device.
//   npm run test:device
// It uses its own port and folders, so a running dash is not touched. It only presses timer buttons.
// Working on an adapter for another device? Point it at your browser and run these same tests:
// DEVICE_ENV is the variable that gives your adapter the debug port, see src/device/chromium.rs.
import test, { before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const DEVICE_ENV = process.env.DEVICE_ENV || 'USB_DASH_CHROMIUM';
const root = new URL('../..', import.meta.url).pathname;
const START = 'data:text/html;charset=utf-8,' + encodeURIComponent('<!DOCTYPE html><title>Dash</title>waiting');
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const freePort = () => new Promise((r) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => r(port)); }); });
let dir, port, debug, service, device, log = '';

async function until(what, ok, ms = 8000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await Promise.resolve().then(ok).catch(() => false);
    if (v) return v;
    if (Date.now() > end) throw new Error(`waited too long: ${what}\nservice log:\n${log}`);
    await pause(50);
  }
}
const stop = (p) => new Promise((r) => { if (!p || p.exitCode !== null || p.signalCode) return r(); p.on('exit', r); p.kill(); });

/** The device with its page open, and a line of our own to look at the page and press buttons. */
async function plugIn(url = START) {
  const child = spawn('chromium', ['--headless=new', '--disable-gpu', '--no-first-run', `--remote-debugging-port=${debug}`, `--user-data-dir=${dir}/browser`, '--window-size=1280,800', url], { stdio: 'ignore' });
  const tab = await until('the browser', async () => (await (await fetch(`http://127.0.0.1:${debug}/json`)).json()).find((t) => t.type === 'page'));
  const ws = new WebSocket(tab.webSocketDebuggerUrl), wait = new Map();
  let id = 0;
  await new Promise((r, no) => { ws.onopen = r; ws.onerror = no; });
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id); };
  const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const ev = async (expression) => {
    const { result } = await send('Runtime.evaluate', { expression, returnByValue: true });
    if (result?.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description);
    return result?.result?.value;
  };
  return { ev, reload: () => send('Page.reload'), press: (sel) => ev(`document.querySelector(${JSON.stringify(sel)}).click()`), running: () => ev('!!window.Dash && document.getElementById("off").classList.contains("hide")'), unplug: async () => { ws.close(); await stop(child); } };
}
const timerRuns = () => device.ev('!!document.querySelector("[data-id=\'focus.pause\']")');

before(async () => {
  dir = mkdtempSync(join(tmpdir(), 'dash-device-'));
  [port, debug] = [await freePort(), await freePort()];
  mkdirSync(`${dir}/run`, { mode: 0o700 });
  mkdirSync(`${dir}/config/usb-dash`, { recursive: true });
  writeFileSync(`${dir}/config/usb-dash/config.toml`, `port = ${port}\n[[macro]]\nid = "only"\nlabel = "Only one"\ncommand = "true"\n`);
  const env = { ...process.env, USB_DASH_TEST: '1', [DEVICE_ENV]: String(debug), XDG_RUNTIME_DIR: `${dir}/run`, XDG_CONFIG_HOME: `${dir}/config` };
  service = spawn(`${root}target/dev/debug/usb-dash`, { env, stdio: ['ignore', 'ignore', 'pipe'] });
  service.stderr.on('data', (d) => { log += d; });
  await until('the service', () => log.includes('preview:'));
});
after(async () => {
  await device?.unplug();
  await stop(service);
  if (dir) rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
});

test('a normal website on the device is never touched', async () => {
  device = await plugIn('data:text/html,<title>My bank</title>hello');
  await pause(1500);
  assert.equal(await device.ev('!window.Dash && document.body.textContent'), 'hello');
  await device.unplug();
});

test('the dash comes up with everything and follows changes', async () => {
  device = await plugIn();
  await until('the dash', () => device.running());
  assert.equal(await device.ev('document.querySelector("#macros").textContent'), 'Only one');
  const conf = `${dir}/config/usb-dash/config.toml`;
  writeFileSync(conf, readFileSync(conf, 'utf8').replace('Only one', 'New name'));
  await until('the new name', async () => (await device.ev('document.querySelector("#macros").textContent')) === 'New name');
});

test('a tap arrives once, and an old one that comes again does nothing', async () => {
  await device.press('[data-id="focus.start.25"]');
  await until('the timer', timerRuns);
  const tap = await device.ev('JSON.stringify({ id: "focus.start.25", n: Dash.seq(), s: Dash.run })');
  await device.press('[data-id="focus.reset"]');
  await until('the reset', async () => !(await timerRuns()));
  await device.ev(`console.log('DASH:' + ${JSON.stringify(tap)})`);
  await pause(700);
  assert.equal(await timerRuns(), false);
});

const cpu = () => device.ev('document.querySelector("#cpu .big").textContent');
test('the System screen gets its numbers, also after another screen took the laptop away', async () => {
  await device.press('[data-nav="system"]');
  await until('the numbers', async () => /%/.test(await cpu()), 2500);
  // The preview, or a second device, goes to its own Home screen.
  const other = new WebSocket(`ws://127.0.0.1:${port}/ws`, { headers: { Origin: `http://127.0.0.1:${port}` } });
  await new Promise((r) => { other.onopen = r; });
  other.send(JSON.stringify({ run: 'o', seq: 0 }));
  other.send('DASH:' + JSON.stringify({ id: 'nav.home', n: 1, s: 'o' }));
  await until('no numbers', async () => (await cpu()) === '--', 2500);
  await until('the numbers again', async () => /%/.test(await cpu()), 5000);
  other.close();
  await device.press('[data-nav="home"]');
});

test('a device that may not approve gets no permission question', async () => {
  const url = readFileSync(`${dir}/run/usb-dash/url`, 'utf8').trim().replace('/status/', '/ask/');
  const body = JSON.stringify({ report: { id: 's1', state: 'needs', name: 'agent', doing: 'Wants to run ls', key: 'k' }, what: 'wants to run a command', folder: '/tmp', text: 'ls', whole: true });
  const answer = await fetch(url, { method: 'POST', body, signal: AbortSignal.timeout(4000) }); // it does not wait for this device
  assert.deepEqual([answer.status, await answer.text()], [200, '']);
  await until('the agent', () => device.ev('!!document.querySelector("#agents .needs")'));
  assert.equal(await device.ev('document.getElementById("ask").classList.contains("hide")'), true);
});

test('it comes back by itself after the cable was out', async () => {
  await device.unplug();
  await until('the log', () => log.includes('link lost'));
  device = await plugIn();
  await until('the dash', () => device.running());
  await device.press('[data-id="focus.start.5"]');
  await until('the timer', timerRuns);
});

test('it comes back by itself after the page was reloaded', async () => {
  const run = await device.ev('Dash.run');
  await device.reload();
  await until('the dash', async () => (await device.running()) && (await device.ev('Dash.run')) !== run, 12000);
});

test('it notices when the service ends', async () => {
  await stop(service);
  await until('the screen that says so', async () => !(await device.running()), 9000);
});
