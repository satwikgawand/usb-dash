#!/bin/bash
# The Terminal tab with a private tmux, then Allow, Deny and agent output with a real Claude Code session (Haiku, uses a little of your plan).
# Runs a test copy of the dash with its own port and folder. The running dash and the iPad are not used.
# Needs a folder that Claude Code trusts: test/claude-live.sh folder
set -e
dir=$(realpath "$1"); cd "$(dirname "$0")/.."
cargo build -q --target-dir target/dev
tmp=$(mktemp -d); mkdir -p "$tmp/run" "$tmp/config/usb-dash" "$tmp/out"; chmod 700 "$tmp/run"
echo 'port = 47399' > "$tmp/config/usb-dash/config.toml"
# A tmux of its own. The test uses only this socket and never your tmux.
mkdir -m 700 "$tmp/tmux" "$tmp/tmux/tmux-$UID"
USB_DASH_TEST=1 TMUX_TMPDIR="$tmp/tmux" XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" target/dev/debug/usb-dash 2> "$tmp/log" & dash=$!
trap 'kill $dash; cat "$tmp/log"; rm -r "$tmp"' EXIT
for _ in $(seq 40); do [ -e "$tmp/run/usb-dash/url" ] && break; sleep 0.1; done
# The hooks of this session find the test copy through XDG_RUNTIME_DIR.
XDG_RUNTIME_DIR="$tmp/run" timeout 95 node test/claude-live.mjs "$dir" 47399 "$tmp/out" "$tmp/tmux/tmux-$UID/default"
