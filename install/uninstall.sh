#!/bin/bash
# Removes the service and its files. Keeps this folder and ~/.config/usb-dash.
cd "$(dirname "$(readlink -f "$0")")/.." || exit 1
node install/claude-hooks.mjs remove || echo "Remove the \"usb-dash hook\" entries from ~/.claude/settings.json by hand."
systemctl --user disable --now usb-dash.service
rm -f ~/.config/systemd/user/usb-dash.service
rm -f ~/.local/lib/usb-dash/usb-dash ~/.local/lib/usb-dash/ios_webkit_debug_proxy
rmdir ~/.local/lib/usb-dash 2>/dev/null
systemctl --user daemon-reload
echo "Removed. You can also delete the Dash icon on the iPad, and run: sudo pacman -Rs usbmuxd"
