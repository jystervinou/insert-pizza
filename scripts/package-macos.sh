#!/bin/sh
# Build a self-contained "Insert Pizza.app" to send to someone: MAME, its
# shared files and every Homebrew library are copied inside, so the other Mac
# needs nothing installed. Result: target/Insert-Pizza-macOS.zip
#
# Limits: the copy of MAME comes from this Mac's Homebrew, so the other Mac
# needs the same kind of processor (Apple silicon) and a macOS at least as
# recent as the one MAME was built for (printed below).
set -eu

cd "$(dirname "$0")/.."
project=$(pwd -P)
sh scripts/macos-app.sh >/dev/null
app="$project/target/Insert Pizza.app"
frameworks="$app/Contents/Frameworks"

mame=$(command -v mame || true)
[ -n "$mame" ] || mame=/opt/homebrew/bin/mame
[ -x "$mame" ] || { echo "MAME not found: brew install mame" >&2; exit 1; }
mame=$(readlink -f "$mame")
cellar=$(dirname "$(dirname "$mame")")
share="$cellar/share/mame"

rm -rf "$frameworks" "$app/Contents/Resources/mame" "$app/Contents/MacOS/mame"
mkdir -p "$frameworks" "$app/Contents/Resources/mame" "$app/Contents/Resources/licenses"
install -m 755 "$mame" "$app/Contents/MacOS/mame"
# Debug symbols are useless to players: a quarter of MAME's size.
strip -x "$app/Contents/MacOS/mame"
for folder in plugins bgfx artwork samples; do
    [ -d "$share/$folder" ] && cp -R "$share/$folder" "$app/Contents/Resources/mame/"
done
# MAME's own menus, in the languages Insert Pizza speaks.
mkdir -p "$app/Contents/Resources/mame/language"
for language in French Spanish Japanese; do
    [ -d "$share/language/$language" ] && cp -R "$share/language/$language" "$app/Contents/Resources/mame/language/"
done

# Copy a library (and the libraries it needs) into Frameworks, and make
# every binary find them there through @rpath.
bundle() {
    otool -L "$1" | tail -n +2 | awk '{print $1}' | while read -r library; do
        case "$library" in
            /opt/homebrew/*|/usr/local/*) source="$library" ;;
            @rpath/*) source="/opt/homebrew/lib/${library#@rpath/}" ;;
            *) continue ;;
        esac
        name=$(basename "$library")
        if [ ! -f "$frameworks/$name" ]; then
            install -m 755 "$(readlink -f "$source")" "$frameworks/$name"
            install_name_tool -id "@rpath/$name" "$frameworks/$name" 2>/dev/null
            bundle "$frameworks/$name"
        fi
        install_name_tool -change "$library" "@rpath/$name" "$1" 2>/dev/null
    done
}
for binary in "$app/Contents/MacOS/insert-pizza" "$app/Contents/MacOS/mame"; do
    bundle "$binary"
    install_name_tool -add_rpath "@executable_path/../Frameworks" "$binary" 2>/dev/null || true
done

left=$(for file in "$app/Contents/MacOS/"* "$frameworks/"*; do otool -L "$file" | tail -n +2; done | grep -E '/opt/homebrew|/usr/local' || true)
if [ -n "$left" ]; then
    echo "Still linked to Homebrew:" >&2
    echo "$left" >&2
    exit 1
fi

# Licenses: MAME is GPL-2.0-or-later, portions BSD-3-Clause (source:
# github.com/mamedev/mame, tag mame0XXX), SDL is zlib, the fonts are OFL.
# THIRD-PARTY-NOTICES.md and LICENSE are copied by macos-app.sh.
cp "$cellar/COPYING" "$app/Contents/Resources/licenses/MAME-COPYING.txt"
version=$("$mame" -version | cut -d' ' -f1)
tag="mame$(echo "$version" | tr -d .)"
cat > "$app/Contents/Resources/licenses/README.txt" <<NOTE
Insert Pizza includes MAME $version, unmodified, licensed under the GNU
General Public License version 2 or later (MAME-COPYING.txt), with portions
under the 3-clause BSD license. Its source code:
https://github.com/mamedev/mame/tree/$tag
MAME is a registered trademark of Gregory Ember; Insert Pizza is not
affiliated with the MAME team.

SDL 3 (zlib license), FLAC/Ogg (BSD), libjpeg-turbo (BSD/IJG), zstd (BSD),
SQLite (public domain), PortAudio and PortMidi (MIT), pugixml (MIT),
utf8proc (MIT) are included as libraries.
Fonts: Press Start 2P and DotGothic16, SIL Open Font License 1.1.
NOTE
cp assets/*OFL*.txt "$app/Contents/Resources/licenses/" 2>/dev/null || true

for file in "$frameworks/"*; do codesign --force --sign - "$file" >/dev/null 2>&1; done
codesign --force --sign - "$app/Contents/MacOS/mame" >/dev/null 2>&1
codesign --force --sign - "$app" >/dev/null 2>&1
codesign --verify --deep "$app"

minimum=$(otool -l "$app/Contents/MacOS/mame" | awk '/LC_BUILD_VERSION/{found=1} found && /minos/{print $2; exit}')
zip="$project/target/Insert-Pizza-macOS.zip"
rm -f "$zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
printf 'MAME %s, needs Apple silicon and macOS %s or later\n' "$version" "$minimum"
du -h "$zip" | cut -f1 | xargs printf 'Package: %s (%s)\n' "$zip"
