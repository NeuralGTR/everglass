#!/bin/bash
# Runs the check of web pages on a screen of its own, and looks at that screen: a page that scrolled out of its box has to be
# cut off there. The page is red above and blue below, and in the end its red half is outside.
set -u
export DISPLAY=:97
Xvfb $DISPLAY -screen 0 800x600x24 & x=$!
sleep 2
shots=$(mktemp -d)
(for i in $(seq 100 300); do import -window root "$shots/$i.png"; sleep 0.1; done) & s=$!
"$1"; ended=$?
kill $s; wait $s 2>/dev/null
color() { convert "$1" -format "%[hex:p{240,$2}]" info: 2>/dev/null | cut -c1-6; }
good=0 before=0 away=0
for shot in "$shots"/*.png; do
  top=$(color "$shot" 60)
  # The page is there, red or not yet painted.
  [ "$(color "$shot" 20)" != 000000 ] && { [ "$top" = FF0000 ] || [ "$top" = 000000 ]; } && before=1
  # While something is in front, the page is gone and a surface with its address is seen, and no hole.
  [ $before = 1 ] && [ "$top" != FF0000 ] && [ "$top" != 0000FF ] && [ "$top" != 000000 ] && away=1
  # Blue at the top of the box, where red was: it has scrolled.
  [ "$top" = 0000FF ] || continue
  above=$(color "$shot" 20) below=$(color "$shot" 250)
  echo "above the box $above, below it $below"
  # Neither the page nor a hole where it was.
  if [ "$above" != FF0000 ] && [ "$above" != 000000 ] && [ "$below" = "$above" ]; then good=1; fi
done
kill $x
[ -n "${KEEP:-}" ] && cp -r "$shots" "$KEEP"
[ $ended = 0 ] || exit $ended
[ $away = 1 ] || { echo "Where the page went away nothing was drawn."; exit 1; }
[ $good = 1 ] && echo "It is cut off." || { echo "It was never seen cut off."; exit 1; }
