#!/bin/sh
# On-device placement check with a candidate satellite binary, isolated from
# the running session's X server: starts BINARY as a second X display on the
# live compositor (same outputs, same ShojiWM policy, separate Xwayland), runs
# a fixed set of X11 clients on it and prints where each one landed.
#
# usage: tools/check-placement-isolated.sh BINARY [DISPLAY_NUM]
# Needs: a running Wayland session (WAYLAND_DISPLAY, default wayland-1),
#        cc + libX11 headers (builds tools/x11-placement-probe.c), xterm, xrandr.
# The env matches the gebuntu session: compositor scaling, base scale 1.5.
set -u
BIN=${1:?usage: $0 BINARY [DISPLAY_NUM]}
NUM=${2:-47}
HERE=$(cd "$(dirname "$0")" && pwd)
: "${XDG_RUNTIME_DIR:=/run/user/$(id -u)}"
: "${WAYLAND_DISPLAY:=wayland-1}"
export XDG_RUNTIME_DIR WAYLAND_DISPLAY
WORK=$(mktemp -d)
PROBE=$WORK/x11-placement-probe
cc -O2 -o "$PROBE" "$HERE/x11-placement-probe.c" -lX11 || exit 2

XWAYLAND_SATELLITE_COMPOSITOR_SCALING=1 XWAYLAND_SATELLITE_BASE_SCALE=1.5 \
    RUST_LOG=${RUST_LOG:-info} "$BIN" ":$NUM" >"$WORK/satellite.log" 2>&1 &
sat=$!
trap 'kill $sat 2>/dev/null; wait $sat 2>/dev/null' EXIT
export DISPLAY=":$NUM"
for _ in $(seq 50); do xrandr >/dev/null 2>&1 && break; sleep 0.2; done
sleep 1
echo "satellite: $BIN (pid $sat, DISPLAY=$DISPLAY, log $WORK/satellite.log)"
echo "root: $(xrandr | sed -n 's/.*current \([0-9]* x [0-9]*\).*/\1/p' | tr -d ' ')"
xrandr --listmonitors | tail -n +2

# The probe is solid magenta; a screenshot of each output shows where ShojiWM
# really put it, in that output's physical pixels (DP-4 is scale 1, so there
# they are logical pixels and X11 = px * 1.5 + 0,1080). top_margin = rows above the
# window's content (ShojiWM title bar / panel).
OUTPUTS=${OUTPUTS:-DP-4 DP-2 HDMI-A-3}
probe() {
    name=$1; shift
    "$PROBE" "$@" --title "probe-$name" --wait 4 >"$WORK/probe.out" &
    pp=$!
    sleep 2.5
    shot=
    for o in $OUTPUTS; do
        grim -o "$o" "$WORK/shot.png" 2>/dev/null || continue
        r=$(python3 "$HERE/find-magenta.py" "$WORK/shot.png")
        [ "$r" = onscreen=none ] || shot="$shot $o:$r"
    done
    wait $pp
    echo "[$name] $(cat "$WORK/probe.out")"
    echo "    on screen (physical px per output):${shot:- none}"
}
probe xmessage-like 800x600+100+100
probe on-dp4 800x600+300+1300
probe resolve 5160x2160+0+1080 --min 2690x1520 --inc 2x2 --undecorated
probe resolve-1103 5160x2160+0+1103 --min 2690x1520 --inc 2x2 --undecorated
probe game 5160x2160+0+1080
probe game-origin 5160x2160+0+0
probe root-sized 9000x3240+0+0 --min 2690x1520

for spec in "800x600+100+100" "80x24+100+100"; do
    t="xterm-$spec"
    xterm -title "$t" -geometry "$spec" -e sleep 6 &
    xp=$!
    sleep 3
    info=$(xwininfo -name "$t" 2>/dev/null)
    id=$(printf '%s\n' "$info" | awk '/Window id:/ {print $4; exit}')
    get() { printf '%s\n' "$info" | awk -F: -v k="$1" '$1 ~ k { gsub(/ /, "", $2); print $2; exit }'; }
    st=$(xprop -id "$id" _NET_WM_STATE 2>/dev/null | sed 's/.*= //; s/_NET_WM_STATE_//g; s/ //g')
    echo "[xterm $spec] actual=$(get Width)x$(get Height)+$(get 'Absolute upper-left X')+$(get 'Absolute upper-left Y') state=${st:-none}"
    kill $xp 2>/dev/null; wait $xp 2>/dev/null
done
