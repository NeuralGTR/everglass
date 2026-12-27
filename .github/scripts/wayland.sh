#!/bin/bash
# Opens a window on a screen of Wayland that no one sees, without X11, and closes it: the app has to end by itself.
set -u
export XDG_RUNTIME_DIR=$(mktemp -d)
weston --backend=headless --renderer=pixman --socket=here --width=1000 --height=700 --log="$XDG_RUNTIME_DIR/log" & w=$!
for _ in $(seq 100); do
  [ -S "$XDG_RUNTIME_DIR/here" ] && break
  sleep 0.1
done
said=$(env -u DISPLAY WAYLAND_DISPLAY=here END=close timeout 60 "$1")
ended=$?
echo "$said"
kill $w
[ $ended = 0 ] && [[ $said == *"It ended by itself."* ]] || { cat "$XDG_RUNTIME_DIR/log"; exit 1; }
