// Presses real macros, workspaces and timer buttons on the running dash: node test/phase2-live.mjs
// Uses temporary extra macros and puts the config, workspace, microphone and timer back.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync, rmSync } from 'node:fs';
const T = process.env.CLAUDE_JOB_DIR ? process.env.CLAUDE_JOB_DIR + '/tmp' : process.env.XDG_RUNTIME_DIR;
const sh = (c, ...a) => execFileSync(c, a, { encoding: 'utf8' }).trim();
const hypr = (w) => JSON.parse(sh('hyprctl', w, '-j'));
const CONF = process.env.HOME + '/.config/usb-dash/config.toml', conf = readFileSync(CONF, 'utf8'), mark = `${T}/dash-macro-ran`;
rmSync(mark, { force: true });
const state = {}, notes = [];
let n = 0, failed = 0;
const ws = new WebSocket('ws://127.0.0.1:47321/ws', { headers: { Origin: 'http://127.0.0.1:47321' } });
ws.onmessage = (e) => { const m = JSON.parse(e.data); Object.assign(state, m); if (m.note) notes.push(m.note); };
await new Promise((r) => { ws.onopen = r; });
ws.send(JSON.stringify({ run: 't', seq: 0 }));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const tap = (id) => ws.send('DASH:' + JSON.stringify({ id, n: ++n, s: 't' }));
const step = async (name, act, ok, ms = 4000) => {
  notes.length = 0; const t = performance.now(); await act(); let good;
  while (!(good = await ok()) && performance.now() - t < ms) await pause(20);
  if (!good) failed++;
  console.log(`${good ? 'ok  ' : 'FAIL'} ${name}: ${Math.round(performance.now() - t)} ms ${notes.join(' / ')}`);
};
await pause(300);
const home = state.ws.active, count = state.macros.length;
console.log('start: workspaces', JSON.stringify(state.ws), '| macros', state.macros.map((m) => m.id).join(), '| focus', JSON.stringify(state.focus), '| idle', state.idle);
try {
  const other = state.ws.list.find((x) => x !== home);
  await step(`workspace ${other}`, () => tap(`ws:${other}`), () => state.ws.active === other && hypr('activeworkspace').id === other);
  await step(`back to ${home}`, () => tap(`ws:${home}`), () => state.ws.active === home && hypr('activeworkspace').id === home);
  await step('unknown workspace does nothing', async () => { tap('ws:77'); tap('ws:1" })'); await pause(500); }, () => hypr('activeworkspace').id === home);

  await step('timer start', () => tap('focus.start.25'), () => state.focus.state === 'run');
  await step('timer counts', () => {}, () => state.focus.left <= 1498);
  await step('timer pause', () => tap('focus.pause'), () => state.focus.state === 'pause');
  const left = state.focus.left;
  await step('stays paused', () => pause(1300), () => state.focus.left === left);
  await step('timer resume', () => tap('focus.resume'), () => state.focus.state === 'run');
  await step('timer reset', () => tap('focus.reset'), () => state.focus.state === 'off' && state.focus.left === 1500);

  const mic = () => sh('wpctl', 'get-volume', '@DEFAULT_AUDIO_SOURCE@').includes('MUTED'), was = mic();
  await step('microphone', () => tap('macro:mic'), () => mic() !== was);
  await pause(400);
  await step('microphone back', () => tap('macro:mic'), () => mic() === was);
  const before = new Set(hypr('clients').map((c) => c.pid));
  let fresh;
  await step('terminal opens', () => tap('macro:terminal'), () => (fresh = hypr('clients').find((c) => !before.has(c.pid) && c.class === 'foot')));
  if (fresh) {
    console.log('     outside the service:', !readFileSync(`/proc/${fresh.pid}/cgroup`, 'utf8').includes('usb-dash'));
    process.kill(fresh.pid);
  }

  const kept = conf.split('[[macro]]').slice(0, 5).join('[[macro]]');
  await step('config change shows by itself', () => writeFileSync(CONF, `${kept}\n[[macro]]\nid = "t1"\nlabel = "Test"\ncommand = "touch '${mark}'"\n[[macro]]\nid = "t2"\nlabel = "Gone"\ncommand = "no-such-program-x"\n`), () => state.macros.some((m) => m.id === 't2'));
  await step('no command goes to the iPad', () => {}, () => !JSON.stringify(state.macros).includes('touch') && !('command' in state.macros[0]));
  await step('unknown macro does nothing', async () => { tap('macro:nope'); tap(`macro:touch ${mark}`); await pause(500); }, () => !existsSync(mark) && !notes.length);
  await step('macro runs', () => tap('macro:t1'), () => existsSync(mark));
  await step('missing program', () => tap('macro:t2'), () => notes.includes('Command not found'));
  await step('mistake keeps the last good config', async () => { writeFileSync(CONF, 'dock = "top"'); await pause(1800); }, () => state.macros.some((m) => m.id === 't1'));
} finally { writeFileSync(CONF, conf); rmSync(mark, { force: true }); }
await step('config back', () => {}, () => state.macros.length === count);
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
