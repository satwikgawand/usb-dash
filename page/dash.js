/* ES5 only: this runs in iOS 9 Safari. The build checks it.
   Laptop to page: Dash.update({field: value}), or Dash.ping() at least every 2 s.
   Page to laptop: console.log('DASH:' + JSON.stringify({id: 'music.next', n: 12, s: 'k3x9'})).
   n counts up, s names this page load. Safari sends old messages again after a
   reconnect, so the laptop ignores another s and every n up to Dash.seq(). */
(function () {
  'use strict';
  /* An update writes this page over the old one, but the old timers go on and would
     say "Laptop disconnected" over a working page. Timer numbers only count up. */
  (function () { var t = setTimeout(function () {}, 0); while (t > 0) { clearTimeout(t); clearInterval(t); t--; } }());
  var OFFLINE_MS = 6000;
  var RUN = Date.now().toString(36) + Math.floor(Math.random() * 1e6).toString(36);
  var PLAY = 'M6 3l15 9L6 21z', PAUSE = 'M6 4h4v16H6zM14 4h4v16h-4z';
  var PREV = 'M4 4h3v16H4zM20 4v16L8 12z', NEXT = 'M17 4h3v16h-3zM4 4l12 8L4 20z';
  var NOTE = 'M9 18V5l11-2v13M9 18a3 3 0 1 1-6 0a3 3 0 0 1 6 0M20 16a3 3 0 1 1-6 0a3 3 0 0 1 6 0';
  var ICONS = {
    terminal: 'M3 4h18v16H3zM7 9l3 3l-3 3M13 15h4',
    browser: 'M3 4h18v16H3zM3 9h18M6 6.5h1',
    screenshot: 'M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4M9 9h6v6H9z',
    mic: 'M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M6 11a6 6 0 0 0 12 0M12 17v4M4 3l16 18',
    files: 'M3 5h7l2 3h9v12H3z',
    lock: 'M5 11h14v10H5zM8 11V4h8v7M12 15v2',
    theme: 'M4 4h16v16H4zM12 4v16M15 8h2M15 12h2M15 16h2',
    menu: 'M4 6h16M4 12h16M4 18h10',
    night: 'M20 14A8.5 8.5 0 1 1 10 4A7 7 0 0 0 20 14z',
    quiet: 'M6 17h12V10a6 6 0 0 0-12 0zM10 20h4M3 3l18 18',
    awake: 'M4 8h12v7a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4zM16 10h4v5h-4M8 3v2M12 3v2',
    record: 'M12 4a8 8 0 1 0 0 16a8 8 0 0 0 0-16M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6',
    color: 'M12 3l6 8a7 7 0 1 1-12 0z',
    text: 'M5 7V4h14v3M12 4v16M9 20h6',
    clipboard: 'M8 5H5v16h14V5h-3M8 3h8v4H8zM9 12h6M9 16h6',
    image: 'M3 4h18v16H3zM3 17l6-6l5 5l3-3l4 4M15 8h1',
    chat: 'M4 4h16v12H11l-5 4v-4H4zM8 8h8M8 12h5',
    code: 'M8 7l-5 5l5 5M16 7l5 5l-5 5M13.5 5l-3 14',
    app: 'M4 4h16v16H4z'
  };
  var STATES = { needs: 'Needs you', working: 'Working', done: 'Done', ready: 'Ready' };

  var SEE = 'M5 6h14M5 12h14M5 18h9';
  var S = { ask: null, view: null, agents: [], music: null, macros: [], lit: [], ws: { active: 0, list: [] }, focus: { left: 1500, total: 1500, state: 'off' }, stats: null, idle: false };
  var dirty = {}, seq = 0, last = 0, online = false, page = 0, awake = false, noteTimer = 0;
  var COLORS = { bg: '#0B0C16', sel: '#1f253a', line: '#2d3450', mute: '#8a8fb5', fg: '#b5c5db', hi: '#ddf7ff', accent: '#82FB9C', work: '#829dd4', ok: '#4fe88f', warn: '#e0af68', alt: '#7cf8f7' };
  var CSS = document.getElementById('css').textContent;
  var pressed = null, px = 0, py = 0;

  function $(id) { return document.getElementById(id); }
  function each(sel, fn) {
    var list = document.querySelectorAll(sel), i;
    for (i = 0; i < list.length; i++) { fn(list[i]); }
  }
  function esc(s) {
    return String(s === undefined || s === null ? '' : s).replace(/&/g, '&amp;').replace(/</g, '&lt;')
      .replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;');
  }
  function text(el, v) { v = String(v); if (el.textContent !== v) { el.textContent = v; } }
  function html(el, v) { if (el._h !== v) { el._h = v; el.innerHTML = v; } }
  function flag(el, name, on) { if (on) { el.classList.add(name); } else { el.classList.remove(name); } }
  function svg(d, size, cls) {
    return '<svg width="' + size + '" height="' + size + '" viewBox="0 0 24 24" class="' + cls + '"><path d="' + d + '"/></svg>';
  }
  function icon(name) { return ICONS.hasOwnProperty(name) ? ICONS[name] : ICONS.app; }
  function two(n) { return n < 10 ? '0' + n : String(n); }
  function bars(sel, n, on) {
    each(sel, function (el) {
      var i;
      if (el.children.length !== n) { el.innerHTML = new Array(n + 1).join('<i></i>'); }
      for (i = 0; i < n; i++) { flag(el.children[i], 'on', i < on); }
    });
  }

  function send(id) {
    seq++;
    console.log('DASH:' + JSON.stringify({ id: id, n: seq, s: RUN }));
  }
  /* Which screen is open. 'agent' and 'term' share the text screen. */
  var screen = 'home', stick = true, askDone = '', askSince = 0, askEnd = 0, viewId = '', asked = 0, macroPage = 0;
  function show(name) {
    var id = name === 'agent' || name === 'term' ? 'view' : name;
    screen = name;
    if (name === 'term' || name === 'system') { viewId = 'nav.' + name; }
    stick = true;
    if (id === 'view') { S.view = null; draw.view(null); }
    each('.scr', function (el) { flag(el, 'hide', el.id !== id); });
    each('#dock button', function (el) { flag(el, 'on', el.getAttribute('data-nav') === name); });
  }
  function needsYou() {
    var i;
    for (i = 0; i < S.agents.length; i++) { if (S.agents[i].state === 'needs') { return true; } }
    return false;
  }
  function showIdle() { flag($('idle'), 'hide', !S.idle || awake || needsYou()); }

  /* One function for each field, so an update touches only its own part. */
  var draw = {
    theme: function (t) {
      /* iOS 9 does not repaint borders and backgrounds when a CSS variable changes,
         so var(--x) in the stylesheet is only a placeholder for the real color. */
      var k;
      for (k in t) { if (COLORS.hasOwnProperty(k) && /^#[0-9a-fA-F]{6}$/.test(t[k])) { COLORS[k] = t[k]; } }
      text($('css'), CSS.replace(/var\(--([a-z]+)\)/g, function (all, name) { return COLORS[name]; }));
    },
    dock: function (side) { flag($('dash'), 'right', side === 'right'); },
    clock: function (c) { text($('clock'), c.time); text($('idleClock'), c.time); text($('idleDate'), c.date); },
    battery: function (b) { text($('batPct'), b === null ? '--' : b + '%'); flag($('bat'), 'low', b !== null && b <= 20); },
    note: function (n) {
      clearTimeout(noteTimer);
      each('.note', function (el) { text(el, n || 'USB connected'); });
      if (n) { noteTimer = setTimeout(function () { S.note = ''; draw.note(''); }, 2000); }
    },
    agents: function (list) {
      var n = list.length, box = $('agents'), per = n > 6 ? 5 : 6, pages = Math.ceil(n / per), out = '', i, a, st;
      if (needsYou() && draw.hadNeeds !== true) { page = 0; }
      draw.hadNeeds = needsYou();
      if (page >= pages) { page = 0; }
      box.className = n > 4 ? 'tight' : n < 4 ? 'few' : '';
      if (!n) { out = '<div class="empty"><div class="t1">No agents running</div>Start Claude Code in a terminal and it shows up here.</div>'; }
      for (i = page * per; i < Math.min(n, (page + 1) * per); i++) {
        a = list[i];
        st = STATES.hasOwnProperty(a.state) ? a.state : 'ready';
        out += '<div class="arow"><button class="' + st + '" data-id="agent:' + esc(a.id) + '"><div class="in"><div class="who t1 cut">' + esc(a.name) +
          '</div><div class="state">' + STATES[st] + '</div></div><div class="cut doing">' + esc(a.doing) + '</div></button><button class="see" data-id="view:' + esc(a.id) + '">' + svg(SEE, 34, 'line') + '</button></div>';
      }
      if (n > 6) { out += '<button class="more" data-page="1">' + (page + 1 < pages ? 'Show ' + (n - (page + 1) * per) + ' more' : 'Back to the top') + '</button>'; }
      html(box, out);
      showIdle();
    },
    /* Text from the laptop. It stays at the end unless you scroll up. */
    view: function (v) {
      var box = $('viewText'), ok = v && v.kind === screen, tabs = '', ctl = '', i;
      if (screen !== 'agent' && screen !== 'term') { return; }
      text($('viewTitle'), ok ? v.title : screen === 'term' ? 'Term' : 'Agent');
      text(box, ok ? v.text : 'Loading');
      for (i = 0; ok && v.tabs.length > 1 && i < v.tabs.length; i++) {
        tabs += '<button class="' + (v.tabs[i].on ? 'fill' : '') + '" data-id="term.win:' + esc(v.tabs[i].id) + '"><div class="cut">' + esc(v.tabs[i].label) + '</div></button>';
      }
      html($('tabs'), tabs);
      ctl = '<button data-scroll="-1">Scroll up</button><button data-scroll="1">Scroll down</button>';
      if (ok) { ctl += '<button class="go" data-id="' + (v.kind === 'term' ? 'term.open' : 'agent:' + esc(v.id)) + '">Open on laptop</button>'; }
      html($('viewCtl'), ctl);
      if (stick) { box.scrollTop = box.scrollHeight; }
    },
    /* Allow is only there when all of the text is on the screen, and the buttons wait
       a moment, so a tap that was meant for the dash below cannot answer. */
    ask: function (a) {
      var on = !!a && a.id !== askDone, box = $('askText'), fits;
      flag($('ask'), 'hide', !on);
      if (!on) { askSince = 0; return; }
      if ($('ask').getAttribute('data-ask') !== a.id || !askSince) {
        askSince = Date.now(); askEnd = askSince + a.left * 1000;
        $('ask').setAttribute('data-ask', a.id);
        flag($('ask'), 'wait', true);
        setTimeout(function () { flag($('ask'), 'wait', false); }, 800);
      }
      text($('askWho'), a.name + ' ' + a.what);
      text($('askWhere'), 'In ' + a.folder);
      text(box, a.text);
      fits = a.whole === true && box.scrollHeight <= box.clientHeight + 1 && box.scrollWidth <= box.clientWidth + 1;
      flag($('ask'), 'long', !fits);
      askNote();
      html($('askCtl'), '<button data-id="ask.deny:' + esc(a.id) + '">Deny</button><button data-id="agent:' + esc(a.agent) + '">Open on laptop</button>' +
        (fits ? '<button class="fill" data-id="ask.allow:' + esc(a.id) + '">Allow once</button>' : ''));
    },
    music: function (m) {
      each('.has', function (el) { flag(el, 'hide', !m); });
      each('.no', function (el) { flag(el, 'hide', !!m); });
      text(document.querySelector('.player'), m && m.player ? m.player : 'Music');
      if (!m) { return; }
      each('.title', function (el) { text(el, m.title || 'Unknown song'); });
      each('.artist', function (el) { text(el, m.artist || ''); });
      each('.volNum', function (el) { text(el, m.vol); });
      bars('.bars.song', 20, m.len > 0 ? Math.floor(20 * m.pos / m.len) : 0);
      each('#songBox .ctl, #music .ctl', function (el) {
        var s = el.parentNode.id === 'songBox' ? 34 : 48;
        html(el, '<button data-id="music.prev">' + svg(PREV, s, 'solid') + '</button><button class="play fill" data-id="music.toggle">' +
          svg(m.playing ? PAUSE : PLAY, s, 'solid') + '</button><button data-id="music.next">' + svg(NEXT, s, 'solid') + '</button>');
      });
    },
    cover: function (c) {
      var ok = /^data:image\/jpeg;base64,[A-Za-z0-9+\/=]+$/.test(c || '');
      each('.cover', function (el) {
        el.style.backgroundImage = ok ? 'url(' + c + ')' : 'none';
        html(el, ok ? '' : svg(NOTE, 96, 'line').replace('<svg', '<svg style="margin:0 auto"'));
      });
    },
    photo: function (p) {
      var ok = /^data:image\/jpeg;base64,[A-Za-z0-9+\/=]+$/.test(p || '');
      $('idle').style.backgroundImage = ok ? 'url(' + p + ')' : 'none';
      flag($('idle'), 'pic', ok);
    },
    ws: function (w) {
      var out = '', i;
      for (i = 0; i < w.list.length; i++) {
        out += '<button class="' + (w.list[i] === w.active ? 'fill' : '') + '" data-id="ws:' + esc(w.list[i]) + '">' + esc(w.list[i]) + '</button>';
      }
      html($('spaces'), out);
    },
    macros: function (list) {
      var big = '', small = '', tabs = '', pages = Math.ceil(list.length / 8), i, m, on;
      if (macroPage >= pages) { macroPage = 0; }
      for (i = 0; pages > 1 && i < pages; i++) { tabs += '<button class="' + (i === macroPage ? 'fill' : '') + '" data-macros="' + i + '">Page ' + (i + 1) + '</button>'; }
      html($('macroPages'), tabs);
      flag($('macros'), 'paged', pages > 1);
      for (i = 0; i < list.length; i++) {
        m = list[i];
        on = S.lit.indexOf(m.id) >= 0;
        if (Math.floor(i / 8) === macroPage) { big += '<button class="' + (on ? 'fill' : '') + '" data-id="macro:' + esc(m.id) + '"><div class="in">' + svg(icon(m.icon), 52, 'line') + '<div class="cut">' + esc(m.label) + '</div>' + (on ? '<div class="lit">On</div>' : '') + '</div></button>'; }
        if (i < 4) { small += '<button class="' + (on ? 'fill' : '') + '" data-id="macro:' + esc(m.id) + '">' + svg(icon(m.icon), 34, 'line') + '</button>'; }
      }
      html($('macros'), big);
      html($('quick'), small);
    },
    lit: function () { draw.macros(S.macros); },
    focus: function (f) {
      var t = two(Math.floor(f.left / 60)) + ':' + two(f.left % 60), b;
      each('.count', function (el) { text(el, t); });
      bars('.bars.time', 25, Math.ceil(25 * f.left / f.total));
      if (f.state === 'off') { b = '<button class="go" data-id="focus.start.25">25 min</button><button data-id="focus.start.5">5 min</button>'; }
      else {
        b = (f.state === 'run' ? '<button class="go" data-id="focus.pause">Pause</button>' : '<button class="go" data-id="focus.resume">Resume</button>') +
          '<button data-id="focus.reset">Reset</button>';
      }
      each('.focusCtl', function (el) { html(el, b); });
    },
    /* Measured only while this screen is open. */
    stats: function (s) {
      function one(id, v, more) {
        var ok = !!v && typeof v.pct === 'number';
        text($(id).querySelector('.big'), ok ? v.pct + '%' : '--');
        text($(id).querySelector('.more'), ok ? more(v) : s ? 'No numbers for this one' : 'Measuring');
        flag($(id), 'high', ok && v.pct >= 90);
        bars('#' + id + ' .bars', 20, ok ? Math.round(v.pct / 5) : 0);
      }
      one('cpu', s && s.cpu, function (v) { return typeof v.temp === 'number' ? v.temp + ' \u00b0C' : ''; });
      one('gpu', s && s.gpu, function (v) { return typeof v.mhz === 'number' ? v.mhz + ' MHz' : ''; });
      one('ram', s && s.ram, function (v) { return v.used + ' of ' + v.total + ' GB used'; });
      one('disk', s && s.disk, function (v) { return v.free + ' of ' + v.total + ' GB free'; });
    },
    idle: function (on) { if (!on) { awake = false; } showIdle(); }
  };

  function askNote() {
    var n = Math.max(0, Math.ceil((askEnd - Date.now()) / 1000));
    text($('askNote'), ($('ask').classList.contains('long') ? 'Too long to show in full, so you can only allow it on the laptop. ' : 'You can also answer on the laptop. ') + n + ' s');
  }
  function flush() {
    var k;
    if (pressed) { return; } /* do not swap a button under the finger */
    for (k in dirty) { if (dirty.hasOwnProperty(k) && draw.hasOwnProperty(k) && typeof draw[k] === 'function') { draw[k](S[k]); } }
    dirty = {};
  }
  function ping() {
    last = Date.now();
    if (!online) { online = true; flag($('off'), 'hide', true); }
  }
  function update(p) {
    var k;
    for (k in p) { if (p.hasOwnProperty(k)) { S[k] = p[k]; dirty[k] = 1; } }
    ping();
    flush();
  }

  function target(el) {
    while (el && el.getAttribute) {
      if (el.getAttribute('data-id') || el.getAttribute('data-nav') || el.getAttribute('data-page') || el.getAttribute('data-scroll') || el.getAttribute('data-macros')) { return el; }
      el = el.parentNode;
    }
    return null;
  }
  function fire(el) {
    var id = el.getAttribute('data-id'), box = $('viewText');
    if ($('ask').contains(el)) {
      if (Date.now() - askSince < 800 || !online) { return; }
      askDone = $('ask').getAttribute('data-ask');
      send(id);
      draw.ask(S.ask);
      return;
    }
    if (el.getAttribute('data-macros')) { macroPage = Number(el.getAttribute('data-macros')); draw.macros(S.macros); return; }
    if (el.getAttribute('data-scroll')) {
      box.scrollTop += Number(el.getAttribute('data-scroll')) * (box.clientHeight - 52);
      stick = box.scrollTop + box.clientHeight >= box.scrollHeight - 4;
      return;
    }
    if (id && id.indexOf('view:') === 0) { viewId = id; show('agent'); }
    if (el.getAttribute('data-nav')) {
      show(el.getAttribute('data-nav'));
      if (online) { send('nav.' + el.getAttribute('data-nav')); } /* so the laptop knows that the iPad is in use */
      return;
    }
    if (el.getAttribute('data-page')) { page++; dirty.agents = 1; flush(); return; }
    if (id === 'idle.wake') { awake = true; showIdle(); }
    if (online) { send(id); }
  }
  function release() {
    var el = pressed;
    if (el) { flag(el, 'dn', false); pressed = null; flush(); }
    return el;
  }
  document.addEventListener('touchstart', function (e) {
    release();
    if (e.touches.length > 1) { return; }
    pressed = target(e.target);
    if (pressed) { px = e.touches[0].clientX; py = e.touches[0].clientY; flag(pressed, 'dn', true); }
  }, false);
  document.addEventListener('touchmove', function (e) {
    e.preventDefault();
    if (pressed && (Math.abs(e.touches[0].clientX - px) > 24 || Math.abs(e.touches[0].clientY - py) > 24)) { release(); }
  }, false);
  document.addEventListener('touchend', function (e) {
    var el = release();
    e.preventDefault(); /* no 300 ms click after this */
    if (el) { fire(el); }
  }, false);
  document.addEventListener('touchcancel', release, false);
  document.addEventListener('click', function (e) { var el = target(e.target); if (el) { fire(el); } }, false); /* mouse, for the preview */

  function fit() {
    /* The page is at least 1024 x 768 of its own pixels, and zoomed to fill the screen. */
    var w = window.innerWidth, h = window.innerHeight, k = Math.min(w / 1024, h / 768), d = $('dash');
    if (!(k > 0)) { return; }
    d.style.width = Math.floor(w / k + 0.01) + 'px';
    d.style.height = Math.floor(h / k + 0.01) + 'px';
    flag(d, 'tall', h / k > 950);
    d.style.webkitTransform = d.style.transform = k === 1 ? '' : 'scale(' + k + ')';
  }
  window.addEventListener('resize', function () { fit(); draw.ask(S.ask); draw.view(S.view); }, false);
  setInterval(function () {
    /* The laptop forgets the open screen when the service restarts. */
    var reading = screen === 'agent' || screen === 'term';
    var missing = reading ? !S.view || S.view.kind !== screen : screen === 'system' && !S.stats;
    if (online && viewId && missing && ++asked % 3 === 0) { send(viewId); }
    if (askSince) { askNote(); }
    if (online && Date.now() - last > OFFLINE_MS) {
      online = false;
      release();
      text($('offTitle'), 'Laptop disconnected');
      flag($('off'), 'hide', false);
    }
  }, 1000);

  draw.theme(COLORS);
  fit();
  show('home');
  (function () { var k; for (k in S) { if (S.hasOwnProperty(k)) { dirty[k] = 1; } } dirty.cover = 1; dirty.note = 1; flush(); }());
  window.Dash = { update: update, ping: ping, show: show, seq: function () { return seq; }, run: RUN };
}());
