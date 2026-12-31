// A real Claude Code session against a test copy of the dash. Started by test/claude-live.sh.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
const [, , DIR, PORT, OUT, SOCKET] = process.argv;
if (!/^\/tmp\/tmp\.\w+\/tmux\//.test(SOCKET ?? '')) throw new Error('needs the private tmux socket of test/claude-live.sh');
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(CLAUDE|TMUX|HERDR)/.test(k)));
// Every tmux call names the private socket, so none can reach your own tmux.
const tm = (...a) => spawnSync('tmux', ['-S', SOCKET, '-f', '/dev/null', ...a], { env, encoding: 'utf8' }).stdout ?? '';
const scr = () => tm('capture-pane', '-p', '-t', 'x');
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const state = {}, notes = []; let n = 0, failed = 0;
const ws = new WebSocket(`ws://127.0.0.1:${PORT}/ws`, { headers: { Origin: `http://127.0.0.1:${PORT}` } });
ws.onmessage = (e) => { const m = JSON.parse(e.data); Object.assign(state, m); if (m.note) notes.push(m.note); };
await new Promise((r) => { ws.onopen = r; });
ws.send(JSON.stringify({ run: 't', seq: 0 }));
const tap = (id) => ws.send('DASH:' + JSON.stringify({ id, n: ++n, s: 't' }));
const until = async (ok, ms) => { const t = performance.now(); while (!ok()) { if (performance.now() - t > ms) return null; await pause(25); } return Math.round(performance.now() - t); };
const check = (name, ok, more = '') => { if (!ok) failed++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${more}`); };
const say = async (t) => { await until(() => !state.ask, 3000); tm('send-keys', '-t', 'x', '-l', t); await pause(300); tm('send-keys', '-t', 'x', 'Enter'); return until(() => state.ask, 15000); };
const run = (f, c = `touch ${OUT}/${f}`) => say(`Run exactly this bash command, nothing else: ${c}`);
const has = (f) => existsSync(`${OUT}/${f}`);
try {
  tap('nav.term'); await until(() => state.view?.kind === 'term', 3000);
  check('no tmux: says so', /not running/.test(state.view?.text));
  tm('new-session', '-d', '-s', 'one', '-n', 'first', 'echo hello-first; sleep 60');
  tm('new-window', '-t', 'one', '-n', 'second', 'echo hello-second; sleep 60');
  check('terminal shows the active window', await until(() => /hello-second/.test(state.view?.text), 3000) !== null, JSON.stringify(state.view?.tabs));
  tap('term.win:@99'); tap(`term.win:${state.view.tabs[0].id}`);
  check('a tab changes the window', await until(() => /hello-first/.test(state.view?.text) && state.view.tabs[0].on, 3000) !== null);
  tm('kill-session', '-t', 'one'); tap('nav.home');

  tm('new-session', '-d', '-s', 'x', '-x', '110', '-y', '40', '-c', DIR, 'claude --model haiku --permission-mode default');
  check('session starts', await until(() => /manual mode|\? for shortcuts/.test(scr()), 12000) !== null);
  await pause(700);

  check('question reaches the iPad', await run('one.txt') !== null, `"${state.ask?.what}" in ${state.ask?.folder}: ${state.ask?.text}`);
  check('terminal question works at the same time', /Do you want|1\. Yes/.test(scr()) || await until(() => /1\. Yes/.test(scr()), 1500) !== null);
  tap(`ask.allow:${state.ask.id}`); let t = await until(() => has('one.txt'), 5000);
  check('Allow runs it', t !== null, `${t} ms`);
  const agent = state.agents.find((a) => a.name === 'demo-project')?.id;

  await until(() => state.agents.find((a) => a.id === agent)?.state === 'done', 10000);
  await run('two.txt'); tap(`ask.deny:${state.ask?.id}`);
  check('Deny stops it', await until(() => /denied this on the iPad/i.test(scr()), 6000) !== null && !has('two.txt'));

  await until(() => state.agents.find((a) => a.id === agent)?.state === 'done', 10000);
  await run('three.txt'); await until(() => /1\. Yes/.test(scr()), 2000); tm('send-keys', '-t', 'x', 'Enter');
  t = await until(() => !state.ask, 5000);
  check('answered in the terminal: leaves the iPad', t !== null && has('three.txt'), `${t} ms`);

  tap(`view:${agent}`); await until(() => state.view?.kind === 'agent', 3000);
  check('agent output', /Ran touch/.test(state.view?.text), JSON.stringify(state.view?.text?.slice(-90)));
  tap('nav.home'); check('output stops with Home', await until(() => state.view === null, 2000) !== null);

  await until(() => state.agents.find((a) => a.id === agent)?.state === 'done', 10000);
  await run('four.txt'); const t0 = performance.now(); await until(() => !state.ask, 23000);
  const waited = (performance.now() - t0) / 1000;
  check('no tap: no decision after 20 s', waited > 18.5 && waited < 21 && /1\. Yes/.test(scr()) && !has('four.txt') && state.agents.find((a) => a.id === agent)?.state === 'needs', `${waited.toFixed(1)} s`);
} finally { tm('kill-session', '-t', 'one'); tm('kill-session', '-t', 'x'); }
console.log(failed ? `${failed} FAILED` : 'all passed'); process.exit(failed ? 1 : 0);
