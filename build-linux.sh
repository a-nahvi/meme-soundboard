#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"

if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo "Build this package on x86-64 Linux." >&2
    exit 1
fi

features=()
case "${1:-}" in
    --with-iconly)
        if [[ ! -f assets/iconly/atlas.png || ! -f assets/iconly/frames.rs ]]; then
            echo "Generate the static Iconly atlas with tools/prepare-iconly-atlas.py first." >&2
            exit 1
        fi
        features=(--features local-iconly)
        ;;
    "") ;;
    *) echo "Usage: bash build-linux.sh [--with-iconly]" >&2; exit 1 ;;
esac

cargo build --release --locked "${features[@]}"
metadata=$(cargo metadata --locked --no-deps --format-version 1)
version=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])' <<< "$metadata")
target=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])' <<< "$metadata")

# Keep the executable at the archive root for portable use and verified in-app updates.
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
install -m 755 "$target/release/meme-soundboard" "$stage/meme-soundboard"
install -m 755 packaging/linux/install.sh "$stage/install.sh"
install -m 644 assets/app.png "$stage/app.png"
install -m 644 LICENSE "$stage/LICENSE"
install -m 644 README.md "$stage/README.md"
install -m 644 THIRD_PARTY_NOTICES.md "$stage/THIRD_PARTY_NOTICES.md"
mkdir -p "$stage/assets"
cp -r assets/licenses "$stage/assets/"

mkdir -p dist
package=dist/meme-soundboard-linux-x64.tar.gz
tar -czf "$package" -C "$stage" meme-soundboard install.sh app.png LICENSE README.md THIRD_PARTY_NOTICES.md assets
python3 - "$version" "$package" > dist/meme-soundboard-linux-update.json <<'PY'
import hashlib
import json
import os
import sys

version, package = sys.argv[1:]
digest = hashlib.sha256()
with open(package, "rb") as source:
    for chunk in iter(lambda: source.read(1024 * 1024), b""):
        digest.update(chunk)
print(json.dumps({"version": version, "size": os.path.getsize(package), "sha256": digest.hexdigest()}, indent=2))
PY
printf '%s\n' "$package"
