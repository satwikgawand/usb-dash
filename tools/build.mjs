// Joins page/dash.{html,css,js} into one file and stops on anything iOS 9 cannot run.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { parse } from 'acorn';

export const jsProblems = (js) => {
  const out = [];
  try { parse(js, { ecmaVersion: 5 }); } catch (e) { out.push(`dash.js is not ES5: ${e.message}`); }
  const banned = /\b(fetch|Promise|Symbol|Map|Set|WeakMap|Proxy|Object\.(?:entries|values|assign)|Array\.from|URLSearchParams|IntersectionObserver|ResizeObserver|requestIdleCallback)\b\s*[.(]|\.(padStart|padEnd|includes|closest|append|prepend|replaceWith|replaceAll|flat|flatMap|matchAll|toggleAttribute)\(/g;
  for (const m of js.matchAll(banned)) out.push(`dash.js uses ${m[0]} which iOS 9 lacks or only half supports`);
  return out;
};
export const cssProblems = (raw) => {
  const css = raw.replace(/\/\*[\s\S]*?\*\//g, '');
  const out = [];
  for (const m of css.matchAll(/(?:^|[;{\s])((?:row-|column-)?gap|grid[a-z-]*|inset|aspect-ratio|backdrop-filter|filter|box-shadow|text-shadow|animation[a-z-]*|object-fit)\s*:|display\s*:\s*(?:inline-)?grid|\b(?:min|max|clamp)\(|@import|url\(/g)) out.push(`dash.css uses ${m[0].trim()}`);
  return out;
};
export const htmlProblems = (html) => [...html.matchAll(/(?:src|href)\s*=\s*"[^"]*"|\.webp/g)].map((m) => `dash.html loads an outside file: ${m[0]}`);

export function build() {
  const read = (n) => readFileSync(new URL(`../page/${n}`, import.meta.url), 'utf8');
  const [html, css, js] = ['dash.html', 'dash.css', 'dash.js'].map(read);
  const problems = [...jsProblems(js), ...cssProblems(css), ...htmlProblems(html)];
  if (/<\/script/i.test(js)) problems.push('dash.js contains </script');
  if (problems.length) throw new Error('Not safe for iOS 9:\n  ' + problems.join('\n  '));
  const page = html.replace('/*CSS*/', () => css).replace('/*JS*/', () => js);
  mkdirSync(new URL('../page/dist/', import.meta.url), { recursive: true });
  writeFileSync(new URL('../page/dist/dash.html', import.meta.url), page);
  return page;
}
if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { console.log(`page/dist/dash.html built, ${build().length} bytes, iOS 9 checks passed`); }
  catch (e) { console.error(e.message); process.exit(1); }
}
