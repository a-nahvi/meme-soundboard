#!/usr/bin/env sh
set -eu

source_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
xdg_data=${XDG_DATA_HOME:-"$HOME/.local/share"}
app_id=io.github.a_nahvi.MemeSoundboard
destination=$xdg_data/meme-soundboard
icons=$xdg_data/icons/hicolor/64x64/apps
applications=$xdg_data/applications

install -d "$destination" "$icons" "$applications"
staged=$(mktemp "$destination/.meme-soundboard.XXXXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m 755 "$source_dir/meme-soundboard" "$staged"
mv -fT -- "$staged" "$destination/meme-soundboard"
install -m 644 "$source_dir/app.png" "$icons/$app_id.png"
install -m 644 "$source_dir/LICENSE" "$source_dir/THIRD_PARTY_NOTICES.md" "$destination/"
install -d "$destination/assets"
cp -r "$source_dir/assets/licenses" "$destination/assets/"

# Exec is a Desktop Entry argument. Escape it after the generic value parser.
exec_path=$(printf '%s' "$destination/meme-soundboard" | sed 's/\\/\\\\\\\\/g; s/["`$]/\\\\&/g; s/%/%%/g')
cat > "$applications/$app_id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Meme Soundboard
Comment=Play sound clips through your microphone
Exec="$exec_path"
Icon=$app_id
Terminal=false
Categories=AudioVideo;Audio;
StartupWMClass=$app_id
EOF
printf 'Installed Meme Soundboard in %s\n' "$destination"
