#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
project=$(pwd -P)
if [ "$(uname -s)" != Darwin ]; then
    printf '%s\n' 'Build the macOS app on a Mac.' >&2
    exit 1
fi

if [ -x "$project/.local/cargo/bin/cargo" ]; then
    export CARGO_HOME="$project/.local/cargo" RUSTUP_HOME="$project/.local/rustup"
    cargo="$CARGO_HOME/bin/cargo"
else
    cargo=cargo
fi

# The folders it is built in are not written into the program (panic
# messages name source files): only paths relative to them. The flags are
# separated by the unit separator, so folders may have spaces.
flags=$(printf '%s\037%s' "--remap-path-prefix=$project=insert-pizza" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo")
CARGO_TARGET_DIR="$project/target" CARGO_ENCODED_RUSTFLAGS="$flags" "$cargo" build --release --locked
app="$project/target/Insert Pizza.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 target/release/insert-pizza "$app/Contents/MacOS/insert-pizza"
install -m 644 assets/InsertPizza.icns "$app/Contents/Resources/InsertPizza.icns"
# Licences: the program's own, and the notice for the MAME a packaged app
# carries (scripts/package-macos.sh adds MAME and its full licence text).
install -m 644 LICENSE "$app/Contents/Resources/LICENSE"
install -m 644 THIRD-PARTY-NOTICES.md "$app/Contents/Resources/THIRD-PARTY-NOTICES.md"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>insert-pizza</string>
    <key>CFBundleIdentifier</key>
    <string>org.insertpizza.arcade</string>
    <key>CFBundleName</key>
    <string>Insert Pizza</string>
    <key>CFBundleDisplayName</key>
    <string>Insert Pizza</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>InsertPizza</string>
    <key>CFBundleShortVersionString</key>
    <string>0.3.1</string>
    <key>CFBundleVersion</key>
    <string>6</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST
# Finder and the Dock cache icons: tell them this one changed.
touch "$app"
codesign --force --sign - "$app"
printf '%s\n' "$app"
