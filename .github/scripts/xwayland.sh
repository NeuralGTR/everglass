#!/bin/bash
# Runs an app that asks for X11 on a screen of Wayland that no one sees, with XWayland beside it.
set -u
export XDG_RUNTIME_DIR=$(mktemp -d)
weston --backend=headless --renderer=pixman --xwayland --socket=here --width=1000 --height=700 --log="$XDG_RUNTIME_DIR/log" & w=$!
for _ in $(seq 100); do
  screen=$(sed -n 's/.*xserver listening on display \(:[0-9]*\).*/\1/p' "$XDG_RUNTIME_DIR/log" 2>/dev/null)
  [ -n "$screen" ] && [ -S "$XDG_RUNTIME_DIR/here" ] && break
  sleep 0.1
done
[ -n "$screen" ] || { cat "$XDG_RUNTIME_DIR/log"; exit 1; }
ended=0
for app in "$@"; do
  WAYLAND_DISPLAY=here DISPLAY=$screen timeout 180 "$app" || { ended=$?; echo "$app ended with $ended"; tail -20 "$XDG_RUNTIME_DIR/log"; break; }
done
kill $w
exit $ended
