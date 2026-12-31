// Prints every agent change with a time. Usage: node test/watch-agents.mjs seconds [tap-id]
const ws = new WebSocket('ws://127.0.0.1:47321/ws', { headers: { Origin: 'http://127.0.0.1:47321' } });
const t = () => new Date().toISOString().slice(11, 23);
ws.onopen = () => { ws.send(JSON.stringify({ run: 'test', seq: 0 })); if (process.argv[3]) setTimeout(() => ws.send('DASH:' + JSON.stringify({ id: process.argv[3], n: 1, s: 'test' })), 300); };
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.agents) console.log(t(), JSON.stringify(m.agents.map((a) => `${a.name}|${a.state}|${a.doing}|${a.id}`))); if (m.note) console.log(t(), 'note:', m.note); };
ws.onerror = () => { console.log('no connection'); process.exit(1); };
setTimeout(() => process.exit(0), Number(process.argv[2]) * 1000);
