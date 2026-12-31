# usb-dash

Turns an old iPad into a small control screen for your Linux laptop, like the screen in a car. It uses only the USB cable: no jailbreak, no Wi-Fi, no App Store.

![Home screen](screenshots/01-home.png)

- **AI agents:** see which one works, is done, or needs you. Tap one to open its window.
- **Allow or Deny:** answer Claude Code permission questions on the iPad.
- **Music:** cover, play, skip and volume. Made for YouTube Music, works with other players.
- **Macros:** up to 24 buttons that run your own commands, with lights for things that are on.
- **System:** CPU, GPU, memory and disk.
- **Also:** focus timer, workspaces, a read-only view of tmux, an idle clock, and the colors of your Omarchy theme.

| Allow or Deny | Macros |
|---|---|
| ![Allow or Deny](screenshots/02-allow-or-deny.png) | ![Macros](screenshots/06-macros-lights.png) |

The pictures are from a real iPad with sample data.

## What it runs on

| Device | Status |
|---|---|
| iPad mini 1, iOS 9.3.5 | **Works.** Tested on the real thing. |
| Other iPads with iOS 9 to 12.1 | Untested. May work as it is. |
| iPads and iPhones with iOS 12.2 or later | Does not work yet. Apple changed the USB connection. |
| Android tablets | No adapter yet. Looks possible. |
| Phones | No layout yet. |

Each kind of device has its own small adapter, and the rest of the code is shared. **Want to add yours?** Point your coding agent at [AGENTS.md](AGENTS.md): it has the steps, the safety rules, and tests that need no hardware.

The laptop side is tested on [Omarchy](https://omarchy.org) 4.6 (Arch Linux, Hyprland). On other Linux desktops, workspaces, opening windows, the lock check and theme colors do not work. Macros and agent taps then do nothing, because the dash treats an unknown lock state as locked.

## How it works
iOS 9 is too old for most apps, so the dash is one web page that you open from the Home Screen. A small Rust service on the laptop updates it through Safari's Web Inspector, over the cable. Taps come back the same way.
- The service and the proxy listen on 127.0.0.1 only. Nothing is open to the network.
- The iPad sends only button IDs. The laptop looks up each ID in your config and ignores unknown ones.

## Setup
1. On Arch, install what it needs: `sudo pacman -S --needed base-devel git usbmuxd libimobiledevice nodejs npm rustup`, then `rustup default stable`.
2. On the iPad, turn on Settings > Safari > Advanced > Web Inspector, and set Auto-Lock to Never. Plug it in and tap Trust.
3. Run `install/install.sh`. The first time, it downloads and builds [ios_webkit_debug_proxy](https://github.com/google/ios-webkit-debug-proxy). It asks before it adds hooks to Claude Code. The service then starts with the desktop.
4. Make the Dash icon: open `about:blank` in Safari on the iPad, run `node tools/make-icon.mjs` on the laptop, and follow the text on the iPad.

After that, plug in the cable and open the Dash icon. To update, run `git pull` and `install/install.sh` again.

## Config
`~/.config/usb-dash/config.toml`. Changes work when you save the file. A mistake shows a notification and keeps the last good values.
- Dock side, idle time, and a photo folder for the idle screen.
- Up to 24 macro buttons, 8 on a page, each with an ID, label, icon and command. The iPad only sends the ID.
- The two Claude buttons open Claude Desktop, and a new Claude Code session in your home folder. For another folder, change `cd ~` in the config.
- A button with an `on` check lights up while that check succeeds. It follows changes made on the laptop within 5 seconds.

While the laptop is locked, macros, workspaces and agent taps do nothing. Music and the focus timer still work.

## Use
- Live preview on the laptop: http://127.0.0.1:47321
- Log: `journalctl --user -u usb-dash -f`
- Picture of the iPad screen: `tools/shot.sh file.png`
- Page with fake data for design work: `npm run preview`, then http://127.0.0.1:47322
- Tests: `npm run test:all` (needs Chromium)

After the service restarts, the iPad can take about 10 seconds to come back. That wait is in iOS.

## Music
The dash shows YouTube Music from any browser, or else the player that is playing. The volume buttons change the laptop volume, because browsers ignore volume changes from outside. Open YouTube Music uses the default browser. Covers show only if the player saves them as a file, as Firefox and Chromium do.

## System
The numbers update every 2 seconds, and only while the screen is open. From 90% they turn yellow. The GPU works with Intel (tested) and AMD (untested). For others it shows no number.

## Allow and Deny
When Claude Code asks for permission, the iPad shows the full command for 20 seconds. The normal question in the terminal works at the same time, and the first answer counts. No tap means no decision.
- Allow is for that one request only. It never adds a permission rule.
- There is no Allow button if the text does not fit on the screen. Hidden characters are written out, like `\u{202e}`.
- Only the iPad gets the question, not the preview. Nothing is shown while the laptop is locked.
- In auto mode Claude Code seldom asks, so you seldom see this.
- Turn it off with `approve = false` in the config.

## Agent output and terminal
The button beside an agent shows what it wrote last and the tools it used. The Term screen shows the tmux session you used last, with its windows as tabs. Both are read-only: the iPad cannot type.

## Agents
If you say yes, `install/install.sh` adds hooks to `~/.claude/settings.json`, after a backup next to it. To add or remove only the hooks: `node install/claude-hooks.mjs add` or `remove`. If the dash is off, the hooks do nothing.

### Other agents
Any program can report a status. The address has a secret that changes when the service starts, so read it each time:

    curl -s "$(cat $XDG_RUNTIME_DIR/usb-dash/url)" -d '{"id":"codex-1","state":"working","name":"website","doing":"Editing files","pid":1234}'

`state` is `ready`, `working`, `needs`, `done` or `end`. Only `id` and `state` are required. With `pid`, a tap opens its window and the entry goes away when the program ends.

## Remove
Run `install/uninstall.sh`. It also removes the Claude Code hooks.

## Code
- `page/`: the page on the device. ES5 and flexbox only; the build stops on most things iOS 9 cannot run.
- `src/hub.rs`: the current state. `src/device/`: the screens that show it, one file per kind of device. `src/preview.rs`: the preview in a browser.
- `src/stats.rs`: the numbers of the System screen.
- `src/agents.rs`: agent sessions. `src/hook.rs` turns Claude Code events into reports.
- `src/music.rs`: the player (MPRIS) and the volume.
- `tools/screenshots.sh`: pictures of every screen with sample data, into `screenshots/`.
- `src/lights.rs`: which macro buttons are on.
- `src/workspaces.rs`, `src/focus.rs`, `src/idle.rs`: as named. `src/actions.rs` runs commands and focuses windows.
- `src/view.rs`: agent output and the Term screen. `test/claude-live.sh` tests these and Allow/Deny with a real session.
- `src/theme.rs`: Omarchy colors, corrected for contrast and for clear status colors.
- `docs/ios9.md`: what we learned about iOS 9 over USB.

## License
MIT, see [LICENSE](LICENSE). `ios_webkit_debug_proxy` is a separate program with its own BSD license. This project contains only a small patch for it, in `install/patches/`.
