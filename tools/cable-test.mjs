// Cable test: node tools/cable-test.mjs [seconds] (default 60)
// Stop the service and run tools/proxy-watch.sh first.
// Draws one button in the Safari tab, reads taps from console events,
// measures delay in both directions, and counts disconnects.
import { appendFileSync } from 'node:fs';

const SECONDS = Number(process.argv[2] || 60);
const LOG = new URL('./cable-test.log', import.meta.url).pathname;
const t0 = performance.now();
const log = (...a) => {
  const line = `[${((performance.now() - t0) / 1000).toFixed(1)}s] ${a.join(' ')}`;
  console.log(line);
  appendFileSync(LOG, line + '\n');
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Runs in iOS 9 Safari: ES5 only.
const PAGE = `(function () {
  if (window.__dash0) { return 'already'; }
  window.__dash0 = { taps: 0 };
  var h = document.head || document.documentElement;
  var m = document.createElement('meta');
  m.name = 'viewport';
  m.content = 'width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no';
  h.appendChild(m);
  document.title = 'USB dash test';
  document.body.style.cssText = 'margin:0;background:#0B0C16';
  document.body.innerHTML = '<div id="b" style="position:absolute;left:10%;top:10%;width:80%;height:80%;' +
    'background:#82FB9C;color:#0B0C16;font:bold 48px Menlo;text-align:center;padding-top:20%;' +
    'box-sizing:border-box;-webkit-user-select:none">TAP ME</div>';
  var b = document.getElementById('b');
  b.addEventListener('touchstart', function (e) {
    e.preventDefault();
    window.__dash0.taps++;
    console.log('DASH:' + JSON.stringify({ id: 'test.tap', n: window.__dash0.taps, t: Date.now() }));
    b.innerHTML = 'Taps: ' + window.__dash0.taps;
  }, false);
  return 'drawn';
})()`;

const INFO = `JSON.stringify({ w: window.innerWidth, h: window.innerHeight, dpr: window.devicePixelRatio,
  ua: navigator.userAgent, cssVars: !!(window.CSS && CSS.supports && CSS.supports('color', 'var(--x)')),
  standalone: !!navigator.standalone })`;

const stats = (a) => {
  if (!a.length) return 'no samples';
  const s = [...a].sort((x, y) => x - y);
  const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))].toFixed(1);
  return `n=${s.length} median=${q(0.5)}ms p95=${q(0.95)}ms max=${s[s.length - 1].toFixed(1)}ms`;
};

async function getJson(url) {
  const r = await fetch(url, { signal: AbortSignal.timeout(2000) });
  return r.json();
}

async function findTab() {
  const devices = await getJson('http://127.0.0.1:9221/json');
  for (const d of devices) {
    const port = String(d.url || '').split(':').pop();
    if (!/^\d+$/.test(port)) continue;
    const tabs = await getJson(`http://127.0.0.1:${port}/json`);
    // Only the page opened from the Home Screen icon counts, not a Safari tab.
    for (const tab of tabs.filter((t) => t.webSocketDebuggerUrl)) {
      const link = await connect(tab.webSocketDebuggerUrl);
      if (await link.eval('!!navigator.standalone').catch(() => false)) return { link, count: tabs.length };
      link.ws.close();
    }
  }
  return null;
}

const rtts = [];
const taps = []; // one-way tap delay, after clock offset correction
let sessions = 0;
let drops = 0;
let lastTap = 0;
let missed = 0;

function connect(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const pending = new Map();
    const link = { ws, open: true, offset: null, bestRtt: Infinity };
    let id = 0;
    link.send = (method, params = {}) => new Promise((res, rej) => {
      const n = ++id;
      const timer = setTimeout(() => { pending.delete(n); rej(new Error(method + ' timed out')); }, 3000);
      pending.set(n, { res, timer });
      ws.send(JSON.stringify({ id: n, method, params }));
    });
    link.eval = async (expression) => {
      const r = await link.send('Runtime.evaluate', { expression, returnByValue: true });
      if (r.error) throw new Error(JSON.stringify(r.error));
      if (r.result.wasThrown) throw new Error('page threw: ' + JSON.stringify(r.result.result));
      return r.result.result.value;
    };
    ws.onopen = () => resolve(link);
    ws.onerror = () => reject(new Error('websocket error'));
    ws.onclose = () => {
      link.open = false;
      for (const p of pending.values()) { clearTimeout(p.timer); p.res({ error: 'closed' }); }
      pending.clear();
    };
    ws.onmessage = (ev) => {
      const at = Date.now();
      const m = JSON.parse(ev.data);
      if (m.id && pending.has(m.id)) {
        const p = pending.get(m.id);
        pending.delete(m.id);
        clearTimeout(p.timer);
        p.res(m);
        return;
      }
      const text = m.method === 'Console.messageAdded' && m.params.message.text;
      if (text && text.startsWith('DASH:')) {
        const msg = JSON.parse(text.slice(5));
        if (msg.n > lastTap + 1) { missed += msg.n - lastTap - 1; log(`missed ${msg.n - lastTap - 1} tap(s)`); }
        lastTap = msg.n;
        const d = link.offset === null ? NaN : at - (msg.t - link.offset);
        if (!Number.isNaN(d)) taps.push(d);
        log(`tap #${msg.n} received, delay ~${d.toFixed(0)}ms (+-${(link.bestRtt / 2).toFixed(0)}ms)`);
      }
    };
  });
}

// Round trip, plus an NTP-style estimate of iPad clock minus laptop clock.
async function ping(link) {
  const wall = Date.now();
  const a = performance.now();
  const remote = await link.eval('Date.now()');
  const rtt = performance.now() - a;
  rtts.push(rtt);
  if (rtt < link.bestRtt) {
    link.bestRtt = rtt;
    link.offset = remote - (wall + rtt / 2);
  }
}

let end = Infinity; // the clock starts at the first connection
let waiting = false;
log(`start, running for ${SECONDS}s`);
while (performance.now() < end) {
  let link;
  try {
    const found = await findTab();
    if (!found) throw new Error('fullscreen Dash page not found');
    link = found.link;
    await link.send('Console.enable');
    const drawn = await link.eval(PAGE);
    sessions++;
    waiting = false;
    log(`connected (session ${sessions}, ${found.count} tab(s)), page ${drawn}`);
    if (sessions === 1) { end = performance.now() + SECONDS * 1000; log('page info', await link.eval(INFO)); }
    for (let i = 0; i < 10; i++) await ping(link);
    while (link.open && performance.now() < end) {
      await ping(link);
      await sleep(500);
    }
    if (!link.open) throw new Error('link closed');
  } catch (e) {
    if (link) { drops++; log('DISCONNECT:', e.message); try { link.ws.close(); } catch {} }
    else if (!waiting) { waiting = true; log('waiting:', e.message); }
    await sleep(500);
  }
}
log('--- result ---');
log('laptop to iPad and back:', stats(rtts));
log('tap to laptop:', stats(taps));
log(`taps missed (made while unplugged count here too): ${missed}`);
log(`sessions=${sessions} disconnects=${drops}`);
process.exit(0);
