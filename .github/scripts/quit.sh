#!/usr/bin/env bash
# Asks an app to quit twice, as the Dock of macOS does: it may ask first, and then ends. Usage: quit.sh path/to/quit
set -euo pipefail
said=$(mktemp)
"$1" > "$said" 2>&1 & app=$!
trap 'kill $app 2>/dev/null || true' EXIT
ask() {
  osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($app).terminate"
}
waits() {
  for _ in $(seq 40); do
    if grep -q "$1" "$said"; then return 0; fi
    sleep 0.25
  done
  echo "Missing: $1. It said:"
  cat "$said"
  return 1
}
waits "The window is there"
ask
waits "Asked first"
sleep 1
kill -0 $app
ask
wait $app
grep "Asked again" "$said"
