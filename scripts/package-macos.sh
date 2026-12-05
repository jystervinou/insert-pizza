#!/bin/sh
# Build a self-contained "Insert Pizza.app" to send to someone: MAME and SDL
# are copied inside, so the other Mac needs nothing installed.
# Result: target/Insert-Pizza-macOS.zip
#
# MAME is the macOS build of sdlmame.lngn.net (made from the mac-a-r0ni/mame
# fork of MAME), SDL the framework of SDL's own release: neither needs
# Homebrew, so the app runs on Apple silicon with macOS 12 or later (printed
# at the end). Both are downloaded once, checked against the sums below and
# kept in target/macos-downloads.
set -eu

mame_version=0.289
mame_url=https://sdlmame.lngn.net/stable/mame0289-arm64.zip
mame_sha256=f1918569d10e214c57249ba2f784f6cc85e566c25bf15c50b693a8f43ce7e2d8
sdl_version=3.4.22
sdl_url=https://github.com/libsdl-org/SDL/releases/download/release-$sdl_version/SDL3-$sdl_version.dmg
sdl_sha256=9f5e89a9280b25ed82fc74f647d56fc75e5aac10da3e79851db43c9725365231

cd "$(dirname "$0")/.."
project=$(pwd -P)
downloads="$project/target/macos-downloads"
mkdir -p "$downloads"

# Download $1 into $downloads once, check it against the sha256 $2, print
# where it is.
fetch() {
    file="$downloads/$(basename "$1")"
    if [ ! -f "$file" ]; then
        echo "Downloading $1" >&2
        curl -fsSL --retry 2 -o "$file.part" "$1"
        mv "$file.part" "$file"
    fi
    if [ "$(shasum -a 256 "$file" | cut -d' ' -f1)" != "$2" ]; then
        rm -f "$file"
        echo "$1 is not the expected file (sha256): run this again to download it again" >&2
        exit 1
    fi
    printf '%s\n' "$file"
}

# MAME, unzipped once.
mame_zip=$(fetch "$mame_url" "$mame_sha256")
mame_dir="${mame_zip%.zip}"
if [ ! -d "$mame_dir" ]; then
    rm -rf "$mame_dir.part"
    unzip -q "$mame_zip" -d "$mame_dir.part"
    mv "$mame_dir.part/$(basename "$mame_dir")" "$mame_dir"
    rm -rf "$mame_dir.part"
fi

# SDL's framework for macOS, taken out of its disk image once.
sdl_dmg=$(fetch "$sdl_url" "$sdl_sha256")
sdl_dir="$downloads/SDL3-$sdl_version"
if [ ! -d "$sdl_dir" ]; then
    mount="$downloads/mount"
    rm -rf "$sdl_dir.part"
    mkdir -p "$mount" "$sdl_dir.part"
    hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mount" "$sdl_dmg" >/dev/null 2>"$downloads/hdiutil.log" ||
        { cat "$downloads/hdiutil.log" >&2; exit 1; }
    copied=0
    ditto "$mount/SDL3.xcframework/macos-arm64_x86_64/SDL3.framework" "$sdl_dir.part/SDL3.framework" &&
        cp "$mount/LICENSE.txt" "$sdl_dir.part/LICENSE.txt" && copied=1
    hdiutil detach "$mount" >/dev/null 2>&1 || true
    rmdir "$mount" 2>/dev/null || true
    [ "$copied" = 1 ] || { echo "SDL3.framework not found in $sdl_dmg" >&2; exit 1; }
    mv "$sdl_dir.part" "$sdl_dir"
fi

sh scripts/macos-app.sh >/dev/null
app="$project/target/Insert Pizza.app"
contents="$app/Contents"
frameworks="$contents/Frameworks"
resources="$contents/Resources"
pizza="$contents/MacOS/insert-pizza"
mame="$contents/MacOS/mame"

rm -rf "$frameworks" "$resources/mame" "$resources/licenses" "$mame"
mkdir -p "$frameworks" "$resources/mame/language" "$resources/licenses"
ditto "$sdl_dir/SDL3.framework" "$frameworks/SDL3.framework"
install -m 755 "$mame_dir/mame" "$mame"
for folder in plugins bgfx artwork samples; do
    cp -R "$mame_dir/$folder" "$resources/mame/"
done
# MAME's own menus, in the languages Insert Pizza speaks.
for language in French Spanish Japanese; do
    cp -R "$mame_dir/language/$language" "$resources/mame/language/"
done

# Both programs find SDL in the app: Insert Pizza was linked to Homebrew's
# SDL when built, MAME looks for SDL in /Library/Frameworks. Their signatures
# are made again below.
codesign --remove-signature "$pizza"
codesign --remove-signature "$mame"
homebrew_sdl=$(otool -L "$pizza" | awk '/libSDL3/ {print $1}')
[ -z "$homebrew_sdl" ] || install_name_tool -change "$homebrew_sdl" @rpath/SDL3.framework/Versions/A/SDL3 "$pizza"
otool -l "$mame" | awk '/cmd LC_RPATH/ {getline; getline; print $2}' | while read -r path; do
    install_name_tool -delete_rpath "$path" "$mame"
done
for binary in "$pizza" "$mame"; do
    install_name_tool -add_rpath @executable_path/../Frameworks "$binary"
done

# Nothing may come from outside the app but macOS itself.
left=$(for file in "$pizza" "$mame" "$frameworks/SDL3.framework/SDL3"; do
    otool -L -arch arm64 "$file" | tail -n +2
done | grep -vE '^[[:space:]]*(/System/Library/|/usr/lib/|@rpath/SDL3\.framework/)' || true)
if [ -n "$left" ]; then
    echo "Still linked outside the app:" >&2
    echo "$left" >&2
    exit 1
fi

# Licenses: MAME is GPL-2.0-or-later, portions BSD-3-Clause, SDL is zlib, the
# fonts are OFL. THIRD-PARTY-NOTICES.md and LICENSE are copied by macos-app.sh.
cp "$mame_dir/COPYING" "$resources/licenses/MAME-COPYING.txt"
cp "$sdl_dir/LICENSE.txt" "$resources/licenses/SDL-LICENSE.txt"
tag="mame$(echo "$mame_version" | tr -d .)"
cat > "$resources/licenses/README.txt" <<NOTE
Insert Pizza includes MAME $mame_version for macOS, as built by sdlmame.lngn.net,
licensed under the GNU General Public License version 2 or later
(MAME-COPYING.txt), with portions under the 3-clause BSD license. Its source
code: https://github.com/mac-a-r0ni/mame/tree/$tag
(MAME's own: https://github.com/mamedev/mame/tree/$tag). Only its library
search path was changed, so that it uses the SDL inside the app. The libraries
built into MAME (FLAC, zlib, zstd, SQLite, PortMidi, libjpeg, pugixml,
utf8proc, Lua...) keep their own licenses, in the 3rdparty folder of that
source. MAME is a registered trademark of Gregory Ember; Insert Pizza is not
affiliated with the MAME team.

SDL $sdl_version (zlib license, SDL-LICENSE.txt): https://libsdl.org
Fonts: Press Start 2P and DotGothic16, SIL Open Font License 1.1.
NOTE
cp assets/*OFL*.txt "$resources/licenses/" 2>/dev/null || true

# The oldest macOS every program accepts, so that an older Mac says so
# instead of failing to open the app.
minimum=$(for file in "$pizza" "$mame" "$frameworks/SDL3.framework/SDL3"; do
    otool -l -arch arm64 "$file" | awk '/cmd LC_BUILD_VERSION/ {found=1} found && /minos/ {print $2; exit}'
done | sort -t. -k1,1n -k2,2n | tail -n 1)
plutil -replace LSMinimumSystemVersion -string "$minimum" "$contents/Info.plist"

codesign --force --sign - "$frameworks/SDL3.framework" >/dev/null 2>&1
codesign --force --sign - "$mame" >/dev/null 2>&1
codesign --force --sign - "$app" >/dev/null 2>&1
codesign --verify --deep --strict "$app"

# MAME starts from inside the app and is the expected version.
version=$("$mame" -version | cut -d' ' -f1)
if [ "$version" != "$mame_version" ]; then
    echo "The MAME in the app answers \"$version\", not $mame_version" >&2
    exit 1
fi

zip="$project/target/Insert-Pizza-macOS.zip"
rm -f "$zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
printf 'MAME %s and SDL %s, needs Apple silicon and macOS %s or later\n' "$mame_version" "$sdl_version" "$minimum"
du -h "$zip" | cut -f1 | xargs printf 'Package: %s (%s)\n' "$zip"
