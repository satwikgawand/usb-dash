// Laptop preview with fake data. 127.0.0.1 only.
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
const PORT = Number(process.env.PORT || 47322);
const file = (p) => readFileSync(new URL(p, import.meta.url));
const routes = {
  '/': ['text/html; charset=utf-8', () => file('./preview.html')],
  '/dash': ['text/html; charset=utf-8', () => file('../page/dist/dash.html')],
  '/fake.mjs': ['text/javascript', () => file('./fake.mjs')],
  '/cover.jpg': ['image/jpeg', () => file('../test/cover.jpg')],
};
createServer((req, res) => {
  const r = routes[req.url.split('?')[0]];
  if (!r) { res.writeHead(404).end('Not found'); return; }
  res.writeHead(200, { 'Content-Type': r[0], 'Cache-Control': 'no-store' }).end(r[1]());
}).listen(PORT, '127.0.0.1', () => console.log(`Preview: http://127.0.0.1:${PORT}`));
