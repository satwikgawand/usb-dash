#!/bin/bash
# Builds the dash and starts it as a user service. Run it again to update.
# Claude Code hooks: it asks first. --hooks or --no-hooks answers that beforehand.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
missing=""
for c in cargo node npm git gcc make autoconf automake libtool pkg-config usbmuxd idevice_id; do command -v "$c" > /dev/null || missing+=" $c"; done
[ -z "$missing" ] || { echo "Missing:$missing. See Setup in README.md." >&2; exit 1; }
[ -x vendor/bin/ios_webkit_debug_proxy ] || install/build-proxy.sh
[ -d node_modules/acorn ] || npm ci --no-audit --no-fund
cargo build --release
lib=~/.local/lib/usb-dash
units=~/.config/systemd/user
mkdir -p "$lib" "$units" ~/.config/usb-dash
[ -e ~/.config/usb-dash/config.toml ] || install -m644 install/config.toml ~/.config/usb-dash/config.toml
install -m755 target/release/usb-dash vendor/bin/ios_webkit_debug_proxy "$lib/"
install -m644 install/usb-dash.service "$units/"
systemctl --user daemon-reload
systemctl --user enable usb-dash.service
systemctl --user restart usb-dash.service
hooks=${1:-}
if [ -z "$hooks" ]; then
  if grep -qs '/usb-dash/usb-dash' ~/.claude/settings.json; then hooks=--hooks # installed before
  elif [ -t 0 ]; then
    read -rp "Add hooks to ~/.claude/settings.json, so the dash shows Claude Code sessions? A backup is made. [y/N] " a
    [[ $a == [yY]* ]] && hooks=--hooks
  fi
fi
if [ "$hooks" = --hooks ]; then node install/claude-hooks.mjs add; else echo "No Claude Code hooks added. To add them: node install/claude-hooks.mjs add"; fi
echo "Installed. Preview: http://127.0.0.1:47321"
