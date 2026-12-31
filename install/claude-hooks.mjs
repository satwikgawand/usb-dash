// Adds the dash hooks to Claude Code, or removes them: node install/claude-hooks.mjs add|remove [file]
// Other hooks and settings stay as they are. Every change first makes a backup.
import { readFileSync, writeFileSync, copyFileSync, renameSync, statSync, realpathSync, existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const MARK = '/usb-dash/usb-dash" hook';
const BIN = '"$HOME/.local/lib/usb-dash/usb-dash"';
// Silent and successful even if the dash was deleted.
const hook = { type: 'command', command: `[ -x ${BIN} ] && ${BIN} hook; exit 0`, timeout: 5 };
const EVENTS = {
  SessionStart: null, UserPromptSubmit: null, PermissionRequest: null, PostToolUse: null, PostToolUseFailure: null,
  Notification: 'permission_prompt|idle_prompt|agent_needs_input|elicitation_dialog|elicitation_url_dialog|elicitation_complete|elicitation_response',
  Stop: null, StopFailure: null, Interrupt: null, SessionEnd: null,
};

export function change(settings, add) {
  const out = structuredClone(settings);
  const hooks = out.hooks ?? {};
  for (const [event, groups] of Object.entries(hooks)) {
    const kept = groups.map((g) => ({ g, hooks: (g.hooks ?? []).filter((h) => !String(h.command ?? '').includes(MARK)) }))
      .filter(({ g, hooks: h }) => h.length || !(g.hooks ?? []).length).map(({ g, hooks: h }) => (g.hooks ? { ...g, hooks: h } : g));
    if (kept.length || !groups.length) hooks[event] = kept; else delete hooks[event];
  }
  if (add) for (const [event, matcher] of Object.entries(EVENTS)) (hooks[event] ??= []).push({ ...(matcher && { matcher }), hooks: [event === 'PermissionRequest' ? { ...hook, timeout: 30 } : hook] });
  if (Object.keys(hooks).length || settings.hooks) out.hooks = hooks;
  if (out.hooks && !Object.keys(out.hooks).length) delete out.hooks;
  return out;
}

if (import.meta.main) {
  const [mode, path = join(homedir(), '.claude/settings.json')] = process.argv.slice(2);
  if (!['add', 'remove'].includes(mode)) { console.error('Usage: claude-hooks.mjs add|remove [file]'); process.exit(2); }
  const file = existsSync(path) ? realpathSync(path) : path;
  const before = existsSync(file) ? readFileSync(file, 'utf8') : null;
  const settings = before === null ? {} : JSON.parse(before); // a broken file stops here, unchanged
  const after = JSON.stringify(change(settings, mode === 'add'), null, 2) + '\n';
  if (JSON.stringify(settings) === JSON.stringify(JSON.parse(after))) { console.log('Claude Code hooks: nothing to change'); process.exit(0); }
  if (before !== null) {
    const backup = `${file}.bak-usb-dash-${new Date().toISOString().replace(/\D/g, '').slice(0, 14)}`;
    copyFileSync(file, backup);
    console.log('Backup:', backup);
  }
  const tmp = `${file}.tmp-usb-dash`;
  writeFileSync(tmp, after, { mode: before === null ? 0o600 : statSync(file).mode & 0o777 });
  renameSync(tmp, file);
  console.log(`Claude Code hooks: ${mode === 'add' ? 'added' : 'removed'}`);
}
