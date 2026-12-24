#!/usr/bin/env bash
# Asks the system for less motion and looks whether a real window hears of it. Usage: still.sh path/to/bench
# It changes the settings of the computer it runs on, so it is for CI.
set -euo pipefail
bench=$1
said=$(mktemp)

# Starts the window and waits until it says what is wanted.
hears() {
  for _ in $(seq 60); do
    if grep -q "less motion: $1" "$said"; then return 0; fi
    sleep 0.5
  done
  echo "Missing: less motion: $1. It said:"
  cat "$said"
  return 1
}

case "$(uname -s)" in
  Linux)
    # Runs inside dbus-run-session and xvfb-run. The desktop is a stand-in that is changed while the window is open.
    python3 .github/scripts/desktop.py &
    desktop=$!
    trap 'kill $desktop $app 2>/dev/null || true' EXIT
    "$bench" motion spring > "$said" 2>&1 & app=$!
    hears false
    kill -USR1 $desktop
    hears true
    ;;
  Darwin)
    defaults write com.apple.universalaccess reduceMotion -bool true
    "$bench" motion spring > "$said" 2>&1 & app=$!
    trap 'kill $app 2>/dev/null || true; defaults delete com.apple.universalaccess reduceMotion' EXIT
    hears true
    ;;
  *)
    set_moves() {
      powershell -NoProfile -Command "Add-Type -Namespace W -Name U -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d);'; [W.U]::SystemParametersInfo(0x1043, 0, [IntPtr]$1, 3)"
    }
    set_moves 0
    "$bench" motion spring > "$said" 2>&1 & app=$!
    trap 'kill $app 2>/dev/null || true; set_moves 1' EXIT
    hears true
    ;;
esac
echo "The window heard of it."
