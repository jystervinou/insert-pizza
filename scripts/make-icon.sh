#!/bin/sh
# Draws the app icon (the pixel pizza slice) and builds assets/InsertPizza.icns.
set -eu

cd "$(dirname "$0")/.."
project=$(pwd -P)
if [ -x "$project/.local/cargo/bin/cargo" ]; then
    export CARGO_HOME="$project/.local/cargo" RUSTUP_HOME="$project/.local/rustup"
    cargo="$CARGO_HOME/bin/cargo"
else
    cargo=cargo
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
INSERT_PIZZA_ICON="$work/icon.png" "$cargo" test --release --locked app_icon -- --ignored >/dev/null
set="$work/InsertPizza.iconset"
mkdir "$set"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$work/icon.png" --out "$set/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$work/icon.png" --out "$set/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set" -o assets/InsertPizza.icns
cp "$work/icon.png" assets/icon.png
printf '%s\n' assets/InsertPizza.icns
