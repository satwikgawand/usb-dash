// Prints the numbers of the System screen from the running dash: node test/stats-live.mjs [seconds]
const ws = new WebSocket('ws://127.0.0.1:47321/ws', { headers: { Origin: 'http://127.0.0.1:47321' } });
let n = 0, t0; const tap = (id) => ws.send('DASH:' + JSON.stringify({ id, n: ++n, s: 't' }));
ws.onopen = () => { ws.send(JSON.stringify({ run: 't', seq: 0 })); t0 = performance.now(); tap('nav.system'); };
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.stats) console.log(`${Math.round(performance.now() - t0)} ms`, JSON.stringify(m.stats)); };
setTimeout(() => { tap('nav.home'); setTimeout(() => process.exit(0), 200); }, 1000 * (process.argv[2] || 10));
