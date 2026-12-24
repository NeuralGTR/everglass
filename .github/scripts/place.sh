#!/usr/bin/env bash
# Asks a stand-in for a Linux desktop where the user is, from a real window. Usage: place.sh path/to/place
# Runs inside dbus-run-session and xvfb-run.
set -euo pipefail
"$1" Failed
for said in "yes Found { latitude: 52.52, longitude: -13.4 }" "no Refused"; do
  python3 .github/scripts/desktop.py "${said%% *}" & desktop=$!
  sleep 2
  "$1" "${said#* }"
  kill $desktop
  wait $desktop || true
done
