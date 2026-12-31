#!/bin/bash
# Saves a picture of the iPad screen while the service runs: tools/shot.sh file.png
f="$XDG_RUNTIME_DIR/usb-dash-shot.b64"; rm -f "$f"
# Only the service. The signal would end a waiting "usb-dash hook".
sent=""
for p in $(pgrep -u "$UID" -x usb-dash); do
  [ "$(tr -cd '\0' < "/proc/$p/cmdline" | wc -c)" = 1 ] && kill -USR1 "$p" && sent=1
done
[ -n "$sent" ] || { echo "the service is not running" >&2; exit 1; }
for _ in $(seq 40); do
  sleep 0.1
  if [ -s "$f" ] && base64 -d "$f" > "$1" 2>/dev/null; then rm -f "$f"; echo "saved $1"; exit 0; fi
done
echo "the iPad did not answer" >&2; exit 1
