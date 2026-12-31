import test from 'node:test';
import assert from 'node:assert/strict';
import { jsProblems, cssProblems, htmlProblems } from '../tools/build.mjs';
import { THEMES } from '../tools/fake.mjs';

test('the build rejects code iOS 9 cannot run', () => {
  for (const js of ['let a = 1;', 'const a = 1;', 'var f = () => 1;', 'var s = `x`;', 'async function f() {}', 'fetch("/x");', '"a".padStart(2);', 'Object.assign({}, {});']) assert.notEqual(jsProblems(js).length, 0, js);
  for (const css of ['a{display:grid}', 'a{gap:4px}', 'a{display:flex;column-gap:4px}', 'a{box-shadow:0 0 1px red}', 'a{background:url(x.png)}', 'a{width:min(1px,2px)}']) assert.notEqual(cssProblems(css).length, 0, css);
  assert.notEqual(htmlProblems('<link href="https://x.test/a.css">').length, 0);
  assert.deepEqual(jsProblems('var a = 1; function f() { return a; }'), []);
  assert.deepEqual(cssProblems('/* no gap: ok */ a{display:flex;margin:1px;min-width:0}'), []);
});

const lum = (h) => { const c = [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
test('text contrast is 4.5:1 or more in every preview theme', () => {
  for (const [name, t] of Object.entries(THEMES)) {
    for (const [fg, bg] of [['fg', 'bg'], ['hi', 'bg'], ['mute', 'bg'], ['accent', 'bg'], ['work', 'bg'], ['ok', 'bg'], ['warn', 'bg'], ['alt', 'bg'], ['bg', 'accent'], ['bg', 'warn'], ['bg', 'hi'], ['hi', 'sel'], ['fg', 'sel']]) {
      const c = contrast(t[fg], t[bg]);
      assert.ok(c >= 4.5, `${name}: ${fg} on ${bg} is ${c.toFixed(2)}`);
    }
  }
});
