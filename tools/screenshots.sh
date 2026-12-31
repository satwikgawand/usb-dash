#!/bin/bash
# Takes pictures of every screen into screenshots/. The dash stops for about half a minute.
cd "$(dirname "$0")/.."
systemctl --user stop usb-dash
bash tools/proxy-watch.sh > /dev/null 2>&1 & proxy=$!
trap 'kill $proxy; wait $proxy 2>/dev/null; systemctl --user start usb-dash' EXIT
timeout 75 node tools/screenshots.mjs
