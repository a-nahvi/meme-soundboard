#!/usr/bin/env bash
set -euo pipefail

app=$(realpath -- "$1")
logs=$(realpath -- "$2")
tools=$(cd "$(dirname "$0")" && pwd)
test_dir=$(mktemp -d)
export LC_ALL=C.UTF-8
export XDG_RUNTIME_DIR="$test_dir/runtime"
export XDG_CONFIG_HOME="$test_dir/config"
export XDG_DATA_HOME="$test_dir/share"
export XDG_CURRENT_DESKTOP=KDE
export XDG_SESSION_TYPE=wayland
export QT_QPA_PLATFORM=wayland
export LIBGL_ALWAYS_SOFTWARE=1
export WAYLAND_DISPLAY=soundboard-qa
export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/pulse/native"
export QT_LOGGING_RULES='xdp-kde-GlobalShortcuts.debug=true'
export PULSE_COOKIE="$XDG_CONFIG_HOME/pulse/cookie"
install_dir="$XDG_DATA_HOME/meme-soundboard"
exe="$install_dir/meme-soundboard"
data="$install_dir/data"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME/xdg-desktop-portal" "$XDG_DATA_HOME/applications" "$data/clips"
chmod 700 "$XDG_RUNTIME_DIR"
mkdir -p "$XDG_CONFIG_HOME/pulse"
(umask 077; head -c 256 /dev/urandom > "$PULSE_COOKIE")
printf '[preferred]\ndefault=kde\n' >"$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf"
cp "$app" "$exe"
cat > "$XDG_DATA_HOME/applications/io.github.a_nahvi.MemeSoundboard.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Meme Soundboard
Exec=$exe
EOF
cat > "$data/settings.json" <<'JSON'
{"appearance":"light","close_to_tray":true,"stop_key":"","automatic_update_checks":false,"local_playback_only":true}
JSON
cat > "$data/library.json" <<'JSON'
[{"id":"wayland-qa","name":"Shortcut focus test","file":"tone.wav","source":"Local file","hotkey":"Ctrl+Alt+7","favorite":false}]
JSON
python3 - "$data/clips/tone.wav" <<'PY'
import array
import math
import sys
import wave

with wave.open(sys.argv[1], "wb") as file:
    file.setparams((1, 2, 48000, 0, "NONE", "not compressed"))
    tone = array.array("h", (int(18000 * math.sin(2 * math.pi * 660 * i / 48000)) for i in range(96000)))
    file.writeframes(tone.tobytes())
PY

pids=()
finish() {
    local status=$?
    if ((status != 0)); then
        scrot -o "$logs/failure.png" || true
        tail -n 25 "$logs/kwin.log" "$logs/portal.log" "$logs/kde-portal.log" \
            "$data/soundboard.log" 2>/dev/null || true
    fi
    cp "$data/soundboard.log" "$logs/soundboard.log" 2>/dev/null || true
    if ((${#pids[@]})); then
        kill "${pids[@]}" 2>/dev/null || true
    fi
}
trap finish EXIT

wait_for() {
    for _ in $(seq 1 100); do
        if "$@" 2>/dev/null; then return 0; fi
        sleep .15
    done
    printf 'Timed out waiting for %s\n' "$*" >&2
    return 1
}

if env DBUS_SESSION_BUS_ADDRESS="unix:path=$test_dir/no-bus" QT_QPA_PLATFORM=offscreen \
    kwin_wayland --help 2>&1 | grep -- '--x11-display' >/dev/null; then
    backend=(--x11-display "$DISPLAY" --width 1200 --height 830)
else
    weston --backend=x11-backend.so --socket=outer-qa --width=1200 --height=830 --scale=1 \
      --shell=kiosk-shell.so --renderer=pixman --idle-time=0 >"$logs/weston.log" 2>&1 &
    pids+=("$!")
    wait_for test -S "$XDG_RUNTIME_DIR/outer-qa"
    backend=(--wayland-display outer-qa)
fi
kwin_wayland "${backend[@]}" --socket "$WAYLAND_DISPLAY" --no-lockscreen >"$logs/kwin.log" 2>&1 &
pids+=("$!")
wait_for test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"

dbus-update-activation-environment XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME \
  XDG_CURRENT_DESKTOP XDG_SESSION_TYPE WAYLAND_DISPLAY QT_QPA_PLATFORM QT_LOGGING_RULES
kde_portal=$(find /usr/libexec /usr/lib -type f -name xdg-desktop-portal-kde -print -quit)
portal=$(find /usr/libexec /usr/lib -type f -name xdg-desktop-portal -print -quit)
"$kde_portal" >"$logs/kde-portal.log" 2>&1 &
pids+=("$!")
gdbus wait --session --timeout 15 org.freedesktop.impl.portal.desktop.kde
"$portal" --replace --verbose >"$logs/portal.log" 2>&1 &
pids+=("$!")
gdbus wait --session --timeout 15 org.freedesktop.portal.Desktop
portal_ready() {
    gdbus introspect --session --dest org.freedesktop.portal.Desktop \
        --object-path /org/freedesktop/portal/desktop >"$logs/portals.txt" &&
        grep -F 'interface org.freedesktop.portal.GlobalShortcuts' "$logs/portals.txt"
}
wait_for portal_ready

python3 "$tools/wayland-test-desktop.py" tray "$test_dir/tray" >"$logs/tray.log" 2>&1 &
pids+=("$!")
wait_for test -f "$test_dir/tray.ready"

pulseaudio --daemonize=no --disable-shm=true --exit-idle-time=-1 -n -L 'module-native-protocol-unix' \
    >"$logs/pulse.log" 2>&1 &
pids+=("$!")
wait_for pactl info >/dev/null 2>&1
pactl load-module module-null-sink sink_name=qa_speakers
pactl set-default-sink qa_speakers

env -u DISPLAY WAYLAND_DEBUG=client "$exe" >"$logs/app.log" 2>&1 &
soundboard=$!
pids+=("$soundboard")
wait_for grep -Eq 'xdg_surface[@#][0-9]+\.ack_configure' "$logs/app.log"
wait_for test -s "$test_dir/tray"
desktop_window=$(xwininfo -root -children | awk '$1 ~ /^0x/ && /1200x830/ {print $1; exit}')
if [[ -z "$desktop_window" ]]; then
    xdotool mousemove 550 350
    desktop_window=$(xdotool getmouselocation --shell | sed -n 's/^WINDOW=//p')
fi
test -n "$desktop_window"
timeout 3s xdotool windowfocus "$desktop_window"
echo "Sent keyboard focus to the nested compositor window $desktop_window."
grep -m 1 'set_app_id("io.github.a_nahvi.MemeSoundboard")' "$logs/app.log"
echo "Soundboard created a native Wayland toplevel."

for _ in $(seq 1 24); do
    if grep -Fq 'Wayland global shortcuts active: 1' "$data/soundboard.log" 2>/dev/null; then break; fi
    scrot -o "$logs/approval.png"
    tesseract "$logs/approval.png" stdout --psm 11 tsv 2>/dev/null > "$logs/approval.tsv"
    button=$(awk -F '\t' 'toupper($12) ~ /^(OK|0K|ALLOW)$/ {print $7+int($9/2), $8+int($10/2); exit}' "$logs/approval.tsv")
    if [[ -n "$button" ]] && grep -iq 'Shortcuts' "$logs/approval.tsv"; then
        read -r x y <<< "$button"
        xdotool mousemove "$x" "$y" click 1
        break
    fi
    sleep .35
done
wait_for grep -Fq 'Wayland global shortcuts active: 1' "$data/soundboard.log"
echo "The KDE portal registered the selected clip shortcut."

# Close the toplevel from KWin and verify that the process and icon live on.
xdotool key alt+F4
wait_for grep -Eq 'xdg_toplevel[@#][0-9]+\.destroy' "$logs/app.log"
kill -0 "$soundboard"
service=$(cat "$test_dir/tray")
timeout 5s gdbus introspect --session --dest "$service" --object-path /StatusNotifierItem >/dev/null

env -u DISPLAY GDK_BACKEND=wayland python3 "$tools/wayland-test-desktop.py" focus "$test_dir/focus" \
  >"$logs/focus.log" 2>&1 &
pids+=("$!")
wait_for grep -qx in "$test_dir/focus"
echo "Another native Wayland application has keyboard focus."
pactl list short sink-inputs >"$logs/sink-inputs.log"
gdbus monitor --session --dest org.freedesktop.portal.Desktop >"$logs/activation.log" 2>&1 &
pids+=("$!")

timeout 7s parec --latency-msec=30 -d qa_speakers.monitor --raw --format=s16le --rate=48000 --channels=1 > "$test_dir/recording.raw" &
capture=$!
sleep .6
xdotool key ctrl+alt+7
wait "$capture" || [[ $? == 124 ]]
grep -qx in "$test_dir/focus"
python3 - "$test_dir/recording.raw" <<'PY'
import array
from pathlib import Path
import sys

samples = array.array("h")
samples.frombytes(Path(sys.argv[1]).read_bytes())
audible = sum(abs(sample) > 1800 for sample in samples)
assert audible > 10000, f"Hotkey did not play the clip ({audible} audible samples)"
print(f"Pressed Ctrl+Alt+7 with Soundboard in the tray and another app focused ({audible} audible samples).")
PY

timeout 5s gdbus call --session --dest "$service" --object-path /StatusNotifierItem \
  --method org.kde.StatusNotifierItem.Activate 0 0
reopened() {
    [[ $(grep -c 'set_app_id("io.github.a_nahvi.MemeSoundboard")' "$logs/app.log") -ge 2 ]]
}
wait_for reopened
sleep .4
kill -0 "$soundboard"
echo "The tray restored the Wayland window in the same Soundboard process."
