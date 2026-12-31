#!/bin/sh
# On-device check for the geometry clamp: open an X11 toplevel that restores an
# oversized geometry (Resolve's 5160x2160+0+1103 by default) and verify that,
# without any maximize, it ends up entirely inside the main output.
#
# usage: tools/check-oversized-placement.sh [OUTPUT] [GEOMETRY]
#   OUTPUT    RandR output name of the main display (default: DP-4)
#   GEOMETRY  X geometry the client requests (default: 5160x2160+0+1103)
# Needs DISPLAY (defaults to :0), xmessage, xwininfo and xrandr.
# Exit status 0 = PASS, 1 = FAIL, 2 = could not run.
set -u
: "${DISPLAY:=:0}"
export DISPLAY
OUTPUT=${1:-DP-4}
GEOMETRY=${2:-5160x2160+0+1103}
TITLE="xwls-clamp-check-$$"

out=$(xrandr --query | awk -v o="$OUTPUT" '$1 == o && $2 == "connected" {
    for (i = 3; i <= NF; i++) if ($i ~ /^[0-9]+x[0-9]+\+-?[0-9]+\+-?[0-9]+$/) { print $i; exit } }')
[ -n "$out" ] || { echo "output $OUTPUT not found in xrandr"; exit 2; }
ow=${out%%x*}; rest=${out#*x}; oh=${rest%%+*}; rest=${rest#*+}; ox=${rest%%+*}; oy=${rest#*+}

xmessage -name "$TITLE" -title "$TITLE" -geometry "$GEOMETRY" "xwayland-satellite clamp check" &
pid=$!
trap 'kill $pid 2>/dev/null' EXIT

# Let the client map and the compositor place it.
info=
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 0.5
    info=$(xwininfo -name "$TITLE" 2>/dev/null) && break
done
[ -n "$info" ] || { echo "test window never appeared"; exit 2; }
sleep 1
info=$(xwininfo -name "$TITLE")
get() { printf '%s\n' "$info" | awk -F: -v k="$1" '$1 ~ k { gsub(/ /, "", $2); print $2; exit }'; }
wx=$(get "Absolute upper-left X"); wy=$(get "Absolute upper-left Y")
ww=$(get "Width"); wh=$(get "Height")

echo "requested: $GEOMETRY"
echo "$OUTPUT:      ${ow}x${oh}+${ox}+${oy}"
echo "window:    ${ww}x${wh}+${wx}+${wy}"
if [ "$wx" -ge "$ox" ] && [ "$wy" -ge "$oy" ] &&
    [ $((wx + ww)) -le $((ox + ow)) ] && [ $((wy + wh)) -le $((oy + oh)) ]; then
    echo "PASS: window lies inside $OUTPUT"
    echo "(Also check by eye that the compositor's title bar is on screen and grabbable.)"
    exit 0
fi
echo "FAIL: window is not inside $OUTPUT"
exit 1
