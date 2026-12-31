#!/bin/bash
# Builds ios_webkit_debug_proxy into vendor/bin, patched to listen on 127.0.0.1 only.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
commit=278bf4874e6d3d3599baa90e1c59f7ac48bb8b1b # v1.9.2
root=$PWD; dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT
git -c advice.detachedHead=false clone -q --depth 1 --branch v1.9.2 https://github.com/google/ios-webkit-debug-proxy "$dir/src"
cd "$dir/src"
[ "$(git rev-parse HEAD)" = "$commit" ] || { echo "The source of ios_webkit_debug_proxy is not the expected version." >&2; exit 1; }
patch -p1 < "$root/install/patches/loopback-only.patch"
! grep -n 's_addr = INADDR_ANY' src/socket_manager.c || { echo "The patch is not complete." >&2; exit 1; }
{ NOCONFIGURE=1 ./autogen.sh && CFLAGS="-O2 -Wno-error=discarded-qualifiers" ./configure LIBS="-lm" --disable-shared && make -j4; } > "$dir/log" 2>&1 || { tail -20 "$dir/log" >&2; exit 1; }
install -Dm755 src/ios_webkit_debug_proxy "$root/vendor/bin/ios_webkit_debug_proxy"
echo "Built vendor/bin/ios_webkit_debug_proxy"
