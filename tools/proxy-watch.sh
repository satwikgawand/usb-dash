#!/bin/bash
# Runs the proxy only while an iPad is attached. usbmuxd exits on unplug and
# the proxy never reconnects to it, so each reconnect needs a new proxy.
PROXY="$(dirname "$(readlink -f "$0")")/../vendor/bin/ios_webkit_debug_proxy"
pid=""; started=0
say() { echo "[$(date +%T)] $*"; }
stop() { [ -n "$pid" ] && kill "$pid" 2>/dev/null && wait "$pid" 2>/dev/null; pid=""; }
start() { "$PROXY" >/dev/null 2>&1 & pid=$!; started=$SECONDS; }
trap 'stop; exit 0' INT TERM EXIT
while true; do
  if timeout 3 idevice_id -l 2>/dev/null | grep -q .; then
    if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
      start; say "iPad attached, proxy started"
    elif [ $((SECONDS - started)) -ge 5 ] && ! ss -ltn | grep -q '127.0.0.1:9222 '; then
      stop; start; say "iPad not ready (locked?), proxy restarted"
    fi
  elif [ -n "$pid" ]; then
    stop; say "iPad detached, proxy stopped"
  fi
  sleep 1
done
