// Presses the on/off macros on the running dash and times the lights: node test/lights-live.mjs
// Every switch is pressed twice, so all of them end as they were.
import { spawnSync } from 'node:child_process';
const ws = new WebSocket('ws://127.0.0.1:47321/ws', { headers: { Origin: 'http://127.0.0.1:47321' } });
let lit, n = 0, failed = 0;
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.lit) lit = m.lit; };
await new Promise((r) => { ws.onopen = r; }); ws.send(JSON.stringify({ run: 't', seq: 0 }));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (ok, ms) => { const t = performance.now(); while (!ok()) { if (performance.now() - t > ms) { failed++; return 'FAIL'; } await pause(20); } return `${Math.round(performance.now() - t)} ms`; };
await until(() => lit, 7000); await pause(500);
const start = JSON.stringify(lit); console.log('on now:', start);
const has = (id) => lit.includes(id);
for (const id of ['mic', 'night', 'quiet', 'awake']) {
  const was = has(id), out = [];
  for (const want of [!was, was]) { ws.send('DASH:' + JSON.stringify({ id: `macro:${id}`, n: ++n, s: 't' })); out.push(await until(() => has(id) === want, 7000)); await pause(400); }
  console.log(`${id}: ${out.join(', back after ')}`);
}
const night = () => spawnSync('omarchy-toggle-nightlight'), was = has('night');
night(); console.log('changed on the laptop:', await until(() => has('night') !== was, 7000)); night(); console.log('and back:', await until(() => has('night') === was, 7000));
console.log(JSON.stringify(lit) === start ? 'all as before' : `DIFFERENT: ${JSON.stringify(lit)}`, failed ? `${failed} FAILED` : ''); process.exit(failed ? 1 : 0);
