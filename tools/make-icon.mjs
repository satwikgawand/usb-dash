// Puts an offline data: page in Safari that can be added to the Home Screen,
// then waits for it to be opened fullscreen and reports the screen size.
const HTML = `<!DOCTYPE html><html><head><meta charset="utf-8"><title>Dash</title>
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no">
</head><body style="margin:0;background:#0B0C16;color:#ddf7ff;font:28px Menlo;text-align:center">
<div id="m" style="padding-top:200px;line-height:1.6"></div><script>
document.getElementById('m').innerHTML = navigator.standalone
  ? 'Fullscreen works<br>' + window.innerWidth + ' x ' + window.innerHeight
  : 'Tap the Share button (box with arrow),<br>then Add to Home Screen, then Add.<br>Open Dash from the Home Screen.';
</script></body></html>`;
const URL_ = 'data:text/html;charset=utf-8,' + encodeURIComponent(HTML);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const json = async (u) => (await fetch(u, { signal: AbortSignal.timeout(2000) })).json();
const run = (ws, expression) => new Promise((res, rej) => {
  const s = new WebSocket(ws);
  const t = setTimeout(() => { s.close(); rej(new Error('timeout')); }, 3000);
  s.onerror = () => { clearTimeout(t); rej(new Error('socket')); };
  s.onopen = () => s.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, returnByValue: true } }));
  s.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id === 1) { clearTimeout(t); s.close(); res(m.result?.result?.value); } };
});
const INFO = 'JSON.stringify({standalone:!!navigator.standalone,w:innerWidth,h:innerHeight,url:location.href.slice(0,30)})';
let sent = 0, last = '';
const end = Date.now() + 10 * 60e3;
while (Date.now() < end) {
  try {
    const tabs = await json('http://127.0.0.1:' + (process.env.PORT || 47332) + '/json');
    for (const t of tabs) {
      if (!t.webSocketDebuggerUrl) continue;
      const raw = await run(t.webSocketDebuggerUrl, INFO).catch(() => null);
      if (!raw) continue;
      if (raw !== last) { console.log(new Date().toTimeString().slice(0, 8), raw); last = raw; }
      const i = JSON.parse(raw);
      if (i.standalone) { console.log('FULLSCREEN OK', i.w + 'x' + i.h); process.exit(0); }
      if (!i.url.startsWith('data:') && sent < 3) {
        sent++;
        await run(t.webSocketDebuggerUrl, 'setTimeout(function(){location.href=' + JSON.stringify(URL_) + '},50);1');
        console.log('sent the fullscreen page to Safari');
      }
    }
  } catch {}
  await sleep(1000);
}
console.log('gave up after 10 minutes'); process.exit(1);
