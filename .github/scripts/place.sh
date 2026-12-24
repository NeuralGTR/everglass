#!/usr/bin/env bash
# Asks a stand-in for a Linux desktop where the user is, from a real window, and lets it press a notification.
# Usage: place.sh path/to/place path/to/notice
# Runs inside dbus-run-session and xvfb-run.
set -euo pipefail
# On a bus of its own, as the desktop's real part may start there and stay.
dbus-run-session -- "$1" Failed
for said in "yes Found { latitude: 52.52, longitude: -13.4 }" "no Refused"; do
  python3 .github/scripts/desktop.py "${said%% *}" & desktop=$!
  sleep 2
  "$1" "${said#* }"
  "$2"
  kill $desktop
  wait $desktop || true
done
