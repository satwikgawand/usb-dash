# iOS 9 over USB

What we measured and learned on an iPad mini 1. `tools/cable-test.mjs` made the numbers.

| Item | Value |
|---|---|
| Product type | iPad2,5 (iPad mini 1, Wi-Fi) |
| iOS | 9.3.5 (13G36) |
| Tap to laptop | 15 of 15 received, median 8 ms, worst 9 ms (limit 200 ms) |
| Laptop to iPad and back | 1,145 samples, median 6 ms, worst 27 ms |
| Disconnects in 10 minutes | 1, the planned unplug |
| Recovery | by itself, about 2 s after the laptop detected the iPad |

An earlier run failed to recover: `usbmuxd` exits on unplug and the proxy never
reconnects to it. The service (`src/device/`) and `tools/proxy-watch.sh` start a new proxy each time.

## Good to know

- **Fullscreen:** a page opened from a Home Screen icon has 1024 x 768. A Safari tab
  has 1024 x 671. The icon points to a `data:` page, so it works offline.
  `tools/make-icon.mjs` puts that page in Safari again if the icon is deleted.
- The iOS status bar still covers the top 20 px of the fullscreen page.
- **Old taps replay:** after a reconnect, `Console.enable` sends every earlier console
  message again. Ignore taps made before the connection.
- Safari and the Home Screen page are listed separately. Use the one where
  `navigator.standalone` is true. A Safari tab in the background may not answer (3 s timeout).
- CSS variables work.
- `ios_webkit_debug_proxy` 1.9.2 listens on all network interfaces. `install/build-proxy.sh`
  builds it with a patch, so that it listens on 127.0.0.1 only.
