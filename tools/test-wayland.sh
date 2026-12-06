#!/usr/bin/env bash
set -euo pipefail

app=$(realpath -- "$1")
test_dir=$(mktemp -d)
export XDG_RUNTIME_DIR="$test_dir/runtime"
export XDG_CONFIG_HOME="$test_dir/config"
export XDG_DATA_HOME="$test_dir/share"
export XDG_CURRENT_DESKTOP=KDE
export XDG_SESSION_TYPE=wayland
export QT_QPA_PLATFORM=wayland
export LIBGL_ALWAYS_SOFTWARE=1
export WAYLAND_DISPLAY=soundboard-qa
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$test_dir/app/data"
chmod 700 "$XDG_RUNTIME_DIR"
cp "$app" "$test_dir/app/meme-soundboard"
printf '%s\n' '{"appearance":"dark","close_to_tray":false,"stop_key":"","automatic_update_checks":false,"local_playback_only":true}' \
  > "$test_dir/app/data/settings.json"

kwin_wayland --x11-display "$DISPLAY" --socket "$WAYLAND_DISPLAY" --width 1200 --height 830 --no-lockscreen \
  >"$test_dir/kwin.log" 2>&1 &
compositor=$!
soundboard=
finish() {
    status=$?
    if ((status != 0)); then
        tail -n 40 "$test_dir/kwin.log"
        tail -n 60 "$test_dir/app.log" 2>/dev/null || true
    fi
    kill "$compositor" ${soundboard:+"$soundboard"} 2>/dev/null || true
}
trap finish EXIT

for _ in $(seq 1 80); do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    sleep .1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"

env -u DISPLAY WAYLAND_DEBUG=client "$test_dir/app/meme-soundboard" >"$test_dir/app.log" 2>&1 &
soundboard=$!
for _ in $(seq 1 100); do
    kill -0 "$soundboard"
    grep -Eq 'xdg_surface@[0-9]+\.ack_configure' "$test_dir/app.log" && break
    sleep .1
done
grep -Eq 'xdg_surface@[0-9]+\.ack_configure' "$test_dir/app.log"
sleep 2
kill -0 "$soundboard"
grep -m 1 'set_app_id("io.github.a_nahvi.MemeSoundboard")' "$test_dir/app.log"
echo "Meme Soundboard opened a native Wayland window on KWin."
