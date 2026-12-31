// Presses one button on the running dash and prints the answer: node test/tap.mjs music.open
// "agent" presses the first agent in the list.
const ws = new WebSocket('ws://127.0.0.1:47321/ws', { headers: { Origin: 'http://127.0.0.1:47321' } });
const tap = (id) => { console.log('tap', id.slice(0, 20)); ws.send('DASH:' + JSON.stringify({ id, n: 1, s: 't' })); };
let sent = false;
ws.onopen = () => { ws.send(JSON.stringify({ run: 't', seq: 0 })); if (process.argv[2] !== 'agent') tap(process.argv[2]); };
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.note) console.log('note:', m.note); if (process.argv[2] === 'agent' && m.agents?.length && !sent) { sent = true; tap('agent:' + m.agents[0].id); } };
setTimeout(() => process.exit(0), 2500);
