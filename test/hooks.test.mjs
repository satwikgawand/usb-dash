import test from 'node:test';
import assert from 'node:assert/strict';
import { change } from '../install/claude-hooks.mjs';

test('hooks are added once, keep other hooks, and are removed cleanly', () => {
  const mine = { theme: 'dark', hooks: { SessionStart: [{ matcher: '^startup$', hooks: [{ type: 'command', command: 'bash herdr.sh' }] }], Stop: [{ hooks: [{ type: 'command', command: 'say done' }] }] } };
  const added = change(mine, true);
  assert.deepEqual(added.hooks.SessionStart[0], mine.hooks.SessionStart[0]);
  assert.equal(added.hooks.Stop.length, 2);
  assert.equal(Object.keys(added.hooks).length, 10);
  assert.deepEqual(change(added, true), added);
  assert.equal(added.hooks.PermissionRequest[0].hooks[0].timeout, 30);
  assert.equal(added.hooks.Stop[1].hooks[0].timeout, 5);
  assert.deepEqual(change(added, false), mine);
  assert.deepEqual(change(change({}, true), false), {});
});
