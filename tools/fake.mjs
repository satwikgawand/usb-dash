// Pretend laptop for the preview and the iPad demo. Runs in Node and in the browser.
export const THEMES = {
  // Hackerman's own yellow and orange are green, so warn is a fixed amber here.
  hackerman: { bg: '#0B0C16', sel: '#1f253a', line: '#2d3450', mute: '#8a8fb5', fg: '#b5c5db', hi: '#ddf7ff', accent: '#82FB9C', work: '#829dd4', ok: '#4fe88f', warn: '#e0af68', alt: '#7cf8f7' },
  'tokyo-night': { bg: '#1a1b26', sel: '#292e42', line: '#414868', mute: '#8f97bd', fg: '#a9b1d6', hi: '#c0caf5', accent: '#7aa2f7', work: '#7aa2f7', ok: '#9ece6a', warn: '#e0af68', alt: '#ad8ee6' },
  gruvbox: { bg: '#282828', sel: '#3c3836', line: '#665c54', mute: '#a89984', fg: '#d4be98', hi: '#ebdbb2', accent: '#7daea3', work: '#7daea3', ok: '#a9b665', warn: '#d8a657', alt: '#d3869b' },
};
const A = (id, name, state, doing) => ({ id, name, state, doing });
const AGENTS = [A('a1', 'usb-dash', 'needs', 'Wants to run cargo test'), A('a2', 'website', 'working', 'Editing 3 files'), A('a3', 'notes', 'done', 'Finished 2 min ago'), A('a4', 'dotfiles', 'ready', 'No task yet')];
const MANY = [...AGENTS, A('a5', 'a-project-with-a-very-long-folder-name', 'working', 'Reading files'), A('a6', 'api', 'done', 'Finished'), A('a7', 'blog', 'ready', 'No task yet'), A('a8', 'games', 'working', 'Running tests')];
const SONGS = [['Night drive', 'Sample artist', 214], ['A very long song title that does not fit on one line', 'Another artist with a long name', 187], ['Morning', 'Third artist', 241]];
const MACROS = [['terminal', 'Terminal'], ['browser', 'Browser'], ['screenshot', 'Screenshot'], ['mic', 'Mute mic'], ['claude', 'Claude Desktop', 'chat'], ['claude-code', 'Claude Code', 'code'], ['files', 'Files'], ['lock', 'Lock'], ['theme', 'Theme'], ['menu', 'Omarchy menu'], ['night', 'Night light'], ['quiet', 'Do not disturb'], ['awake', 'Stay awake'], ['record', 'Record screen'], ['color', 'Pick color'], ['text', 'Copy text'], ['clipboard', 'Clipboard'], ['image', 'Wallpaper']].map(([id, label, icon = id]) => ({ id, label, icon }));

export const SCENARIOS = {
  normal: 'Normal', noAgents: 'No agents', sixAgents: '6 agents', manyAgents: '8 agents', noMusic: 'Nothing playing', idle: 'Idle clock', idleNeeds: 'Idle, but an agent needs you', offline: 'Cable disconnected', ask: 'Permission request', askLong: 'Permission request, too long',
};

export function createFake(send, cover = '') {
  let view = null, scene = '';
  const LONG = Array.from({ length: 60 }, (_, i) => `line ${i} of a file with some text that is quite long, so that it has to continue on the next line`).join('\n');
  const ask = () => (scene.startsWith('ask') ? { id: 'q1', agent: 'a1', name: 'usb-dash', what: 'wants to run a command', folder: '/home/me/code/usb-dash', text: scene === 'askLong' ? LONG : 'cargo test --release &&\n  rm -rf target/old', whole: true, left: 20 } : null);
  let agents, playing, song, pos, vol, ws, focus, offline, music;
  const two = (n) => String(n).padStart(2, '0');
  const clock = () => { const d = new Date(); return { time: `${two(d.getHours())}:${two(d.getMinutes())}`, date: d.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' }) }; };
  const m = () => (music ? { player: 'YouTube Music', title: SONGS[song][0], artist: SONGS[song][1], playing, pos, len: SONGS[song][2], vol } : null);
  const f = () => ({ ...focus });
  let lastClock = '';
  const api = {
    scenario(name) {
      scene = name; view = null;
      agents = { noAgents: [], sixAgents: MANY.slice(0, 6), manyAgents: MANY, idle: AGENTS.slice(1) }[name] || AGENTS;
      music = name !== 'noMusic'; offline = name === 'offline';
      playing = true; song = 0; pos = 80; vol = 40; ws = 1; focus = { left: 1500, total: 1500, state: 'off' };
      if (!offline) api.full(name.startsWith('idle'));
    },
    full(idle = false) {
      send({ clock: clock(), battery: 82, note: '', agents, music: m(), cover, ws: { active: ws, list: [1, 2, 3, 4, 5] }, lit: ['mic', 'night', 'quiet'], macros: scene === 'noMusic' ? MACROS.slice(0, 8) : MACROS, focus: f(), idle, view, ask: ask() });
    },
    theme(name) { send({ theme: THEMES[name] }); },
    dock(side) { send({ dock: side }); },
    tick() { // once a second
      if (offline) return;
      const out = {};
      const c = clock();
      if (c.time !== lastClock) { lastClock = c.time; out.clock = c; }
      if (music && playing) { pos = (pos + 1) % SONGS[song][2]; if (pos % 5 === 0) out.music = m(); }
      if (focus.state === 'run') { focus.left--; if (focus.left <= 0) focus = { left: 1500, total: 1500, state: 'off' }; out.focus = f(); }
      send(out);
    },
    tap(id) {
      if (offline) return;
      const [kind, arg] = id.split(':');
      if (id.startsWith('ask.')) { scene = ''; send({ ask: null, note: kind === 'ask.allow' ? 'Allowed' : 'Denied' }); }
      else if (kind === 'view') send({ view: { kind: 'agent', id: arg, title: agents.find((x) => x.id === arg)?.name, text: LONG, tabs: [] } });
      else if (id === 'nav.system') send({ stats: { cpu: { pct: 23, temp: 54 }, gpu: { pct: 12, mhz: 450 }, ram: { pct: 58, used: 9.2, total: 15.9 }, disk: { pct: 91, free: 42, total: 467 } } });
      else if (id === 'nav.term') send({ view: { kind: 'term', id: '', title: 'Term', text: '$ ls\nCargo.toml  src  page\n$ ', tabs: [1, 2, 3, 4, 5, 6].map((n) => ({ id: `@${n}`, label: `${n} longname`.slice(0, 10), on: n === 2 })) } });
      else if (kind === 'agent') { const a = agents.find((x) => x.id === arg); if (a) send({ note: `Opening ${a.name}`.slice(0, 26) }); }
      else if (kind === 'macro') { const x = MACROS.find((y) => y.id === arg); if (x) send({ note: `Sent: ${x.label}` }); }
      else if (kind === 'ws') { ws = Number(arg); send({ ws: { active: ws, list: [1, 2, 3, 4, 5] } }); }
      else if (id === 'music.open') { music = true; send({ music: m() }); }
      else if (id.startsWith('music.')) {
        if (id === 'music.toggle') playing = !playing;
        if (id === 'music.next' || id === 'music.prev') { song = (song + (id === 'music.next' ? 1 : SONGS.length - 1)) % SONGS.length; pos = 0; }
        if (id === 'music.vol.up') vol = Math.min(100, vol + 5);
        if (id === 'music.vol.down') vol = Math.max(0, vol - 5);
        send({ music: m() });
      } else if (id.startsWith('focus.')) {
        if (id.startsWith('focus.start.')) { const s = id.endsWith('.25') ? 1500 : 300; focus = { left: s, total: s, state: 'run' }; }
        if (id === 'focus.pause') focus.state = 'pause';
        if (id === 'focus.resume') focus.state = 'run';
        if (id === 'focus.reset') focus = { left: 1500, total: 1500, state: 'off' };
        send({ focus: f() });
      }
    },
  };
  return api;
}
