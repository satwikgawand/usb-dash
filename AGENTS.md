# For coding agents

usb-dash shows one web page on a device that is connected by USB cable, and runs what the buttons ask for on the laptop. `README.md` explains it for people. This file is for changing the code, and above all for **adding a device**.

## Rules that must not break
1. **Cable only.** Everything listens on 127.0.0.1. Never open a port to the network, and never turn on `adb tcpip` or similar.
2. **The device sends button IDs, never commands.** The laptop looks up each ID and ignores unknown ones.
3. **`approve` stays `false` for a new device** (see Profile below). Only the owner of the laptop may decide to change it.
4. **Only touch the dash's own page.** Never load the dash over a website that the person has open. `is_dash` in `src/device/inspector.rs` checks this.
5. **Do no harm to the device.** No jailbreak, root, restore, erase, or change of settings. Ask the person to change settings by hand.
6. **Say what is tested.** If nobody tried it on the real device, write "untested" in the README table.

## How it fits together

    laptop state -> src/hub.rs -> src/device/mod.rs (Port, Session) -> adapter -> cable -> page/dash.js
    button ID    <- tap() in src/main.rs <- Session::tap  <- adapter <- cable <- console.log('DASH:...')

- `src/hub.rs` holds the state as named fields (`music`, `agents`, `stats`, ...).
- `src/device/mod.rs` is the only way in for a device. It decides what a device may see and do.
- `src/device/inspector.rs` runs the dash on any page with a Web Inspector or DevTools address: it loads the page, sends updates, reads taps, notices a dead link, and takes pictures.
- `src/device/ipad.rs` is the iPad. `src/device/chromium.rs` is the test device and the shortest example.
- `page/` is the page. One page for all devices.

## Add a device
An adapter answers one question: **how do I get a JavaScript line to the page on this device?** The rest is there already.

1. Make `src/device/<name>.rs` with two things:
   - `pub static PROFILE: Profile = Profile { name: "Android", approve: false };`
   - `pub async fn run(port: Port)`: loop forever. Wait until the device is plugged in, find the dash page, run it, start again when the link breaks. Sleep between tries. Return only if the adapter can never work here, for example when a program is missing, and say why with `port.log`.
2. Add `mod <name>;` and one line in `start()` in `src/device/mod.rs`. Every adapter runs all the time, so it must cost almost nothing while its device is not there. Several devices can be connected at once.
3. **The browser has a DevTools or Web Inspector address?** Find the address and call `inspector::run(&port, Target { .. })`. Copy `chromium.rs`.
4. **It has none?** Then carry the text yourself. `src/preview.rs` does it over a WebSocket in 20 lines:
   - Load `crate::PAGE` on the device and read `Dash.run` and `Dash.seq()`.
   - `let mut session = port.open(run, seq)`. Drop it when the link breaks.
   - Pass everything from `session.update()` to `Dash.update(...)` on the page.
   - Give every console message of the page to `session.tap(...)`.
   - Call `Dash.ping()` or `Dash.update({})` every 2 seconds. After 6 seconds of silence the page says "Laptop disconnected".
5. Run the tests below, then try the real device: plug out and in, lock and unlock it, restart the service, and leave it on for an hour.
6. Add it to the table in `README.md`, with its setup steps. Say what you tested.

### Profile
`approve: true` lets the device answer Claude Code's permission questions. That is only safe if no other program on the laptop can press its buttons. A browser with a debug port on the laptop does not pass: any program, also the agent that asks, can use that port. With `false` the device never gets the question, and `Session` drops the answer.

### Notes for likely devices
- **Android with Chrome (untested, a starting point):** with USB debugging on, `adb forward tcp:<port> localabstract:chrome_devtools_remote` gives the same `/json` list as desktop Chromium, so `chromium.rs` plus finding the device should be most of the work. The page must be open first, with the title `Dash` in a `data:` address, like `tools/make-icon.mjs` makes it. Keep `approve: false`.
- **Another iPad or iPhone:** try `ipad.rs` as it is. From iOS 12.2 on, the Web Inspector wraps its messages (`Target.sendMessageToTarget`). `inspector.rs` does not do that yet.
- **A phone:** the page fills any screen, but it gets too small to read below about 900 pixels on the long side. It needs its own layout first.

## Change the page
- It must run in iOS 9 Safari: ES5, flexbox, no `gap`, no grid, no outside files. `tools/build.mjs` stops on most mistakes.
- The page is at least 1024 x 768 of its own pixels and zooms to fill the screen. A wider or taller screen gives more room, so let one part of each screen grow. `#dash.tall` is set on upright screens.
- Text is 20 px or more, buttons 64 px or more, contrast 4.5:1 or more, and color is never the only sign. No constant animation: old devices are slow.
- **A new field:** `hub.set("name", value)` in Rust, a start value in `S` and a function in `draw` in `dash.js`, and a sample in `tools/fake.mjs`.
- **A new button:** give it `data-id="..."`, handle the ID in `tap()` in `src/main.rs`, and check `actions::locked()` if it does something on the laptop.
- Values from the laptop go through `esc()` or `text()`, never straight into HTML.

## Tests
- `npm test`: the page in headless Chromium, in every scene and several screen sizes.
- `cargo test`: the service.
- `npm run test:device`: the real service with a headless Chromium as the device. It covers start, updates, taps, repeated taps, unplugging, reloading, and permission questions. It does not need hardware, and it **cannot** prove that a cable connection works.
- `npm run test:all`: all of them.
- `SHOTS=dir npm test` saves pictures. Look at them.
- `test/*-live.*` press real buttons on the running dash of the person. Ask before you run them.

Run `install/install.sh` to try a change on the real device. It restarts the running dash.
