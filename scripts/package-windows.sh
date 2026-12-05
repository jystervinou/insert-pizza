#!/bin/sh
# Build Insert Pizza for Windows, ready to send: a folder with the program,
# SDL and MAME, so the other PC needs nothing installed. Made on a Mac, with
# Rust's x86_64-pc-windows-gnu target and the mingw-w64 tools:
#   rustup target add x86_64-pc-windows-gnu
#   brew install mingw-w64
# Result: target/Insert-Pizza-Windows.zip, holding "Insert Pizza/".
#
# MAME is the official Windows build from mamedev.org, SDL the mingw build of
# SDL's own release: both are downloaded once, checked against the sums below
# and kept in target/windows-downloads. The program runs on 64-bit Windows 10
# or later (Windows on ARM runs it too, emulated).
set -eu

mame_version=0.289
mame_tag=mame0289
mame_url=https://github.com/mamedev/mame/releases/download/$mame_tag/${mame_tag}b_x64.exe
mame_sha256=a1aa7912168c9d1b05e611906bc21b8b9be3935822aead36d12a1da363150b7d
sdl_version=3.4.22
sdl_url=https://github.com/libsdl-org/SDL/releases/download/release-$sdl_version/SDL3-devel-$sdl_version-mingw.tar.gz
sdl_sha256=ae41d22d9ce52214e9d691415caaa1205d9e3eedd0a903a87b0202dba73975c0
target=x86_64-pc-windows-gnu
tools=x86_64-w64-mingw32

cd "$(dirname "$0")/.."
project=$(pwd -P)
downloads="$project/target/windows-downloads"
mkdir -p "$downloads"

if [ -x "$project/.local/cargo/bin/cargo" ]; then
    export CARGO_HOME="$project/.local/cargo" RUSTUP_HOME="$project/.local/rustup"
    cargo="$CARGO_HOME/bin/cargo"
else
    cargo=cargo
fi
for tool in "$tools-gcc" "$tools-windres" "$tools-objdump" bsdtar python3 sips zip; do
    command -v "$tool" >/dev/null || { echo "$tool is needed (see the top of this script)" >&2; exit 1; }
done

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

# MAME, unpacked once: the download is a self-extracting 7-Zip archive,
# which bsdtar opens.
mame_exe=$(fetch "$mame_url" "$mame_sha256")
mame_dir="${mame_exe%.exe}"
if [ ! -d "$mame_dir" ]; then
    rm -rf "$mame_dir.part"
    mkdir -p "$mame_dir.part"
    bsdtar -xf "$mame_exe" -C "$mame_dir.part"
    mv "$mame_dir.part" "$mame_dir"
fi

# SDL for mingw: the library to link with and the DLL to ship.
sdl_tar=$(fetch "$sdl_url" "$sdl_sha256")
sdl_dir="$downloads/sdl/SDL3-$sdl_version"
if [ ! -d "$sdl_dir" ]; then
    rm -rf "$downloads/sdl.part"
    mkdir -p "$downloads/sdl.part"
    tar -xzf "$sdl_tar" -C "$downloads/sdl.part"
    mkdir -p "$downloads/sdl"
    mv "$downloads/sdl.part/SDL3-$sdl_version" "$sdl_dir"
    rm -rf "$downloads/sdl.part"
fi
sdl_lib="$sdl_dir/$tools/lib"
sdl_dll="$sdl_dir/$tools/bin/SDL3.dll"

# The program's icon and file details, built into the .exe.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for size in 16 24 32 48 64 256; do
    sips -z "$size" "$size" assets/icon.png --out "$work/icon-$size.png" >/dev/null
done
# An .ico holding the PNGs as they are, from the smallest.
python3 - "$work/InsertPizza.ico" "$work"/icon-16.png "$work"/icon-24.png "$work"/icon-32.png \
    "$work"/icon-48.png "$work"/icon-64.png "$work"/icon-256.png <<'PY'
import struct, sys
out, pngs = sys.argv[1], [open(path, "rb").read() for path in sys.argv[2:]]
header = struct.pack("<HHH", 0, 1, len(pngs))
entries, offset = b"", 6 + 16 * len(pngs)
for png in pngs:
    width, height = struct.unpack(">II", png[16:24])
    entries += struct.pack("<BBBBHHII", width % 256, height % 256, 0, 0, 1, 32, len(png), offset)
    offset += len(png)
open(out, "wb").write(header + entries + b"".join(pngs))
PY
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
commas=$(printf '%s' "$version" | tr . ,)
cat > "$work/insert-pizza.rc" <<RC
1 ICON "InsertPizza.ico"
1 VERSIONINFO
FILEVERSION $commas,0
PRODUCTVERSION $commas,0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Insert Pizza"
      VALUE "ProductName", "Insert Pizza"
      VALUE "FileVersion", "$version"
      VALUE "ProductVersion", "$version"
      VALUE "OriginalFilename", "Insert Pizza.exe"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
RC
(cd "$work" && "$tools-windres" insert-pizza.rc -O coff -o insert-pizza-res.o)

# The folders it is built in are not written into the program (panic
# messages name source files): only paths relative to them. The flags are
# separated by the unit separator, so folders may have spaces.
flags=$(printf '%s\037%s\037%s\037%s' \
    "--remap-path-prefix=$project=insert-pizza" \
    "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo" \
    "-Lnative=$sdl_lib" \
    "-Clink-arg=$work/insert-pizza-res.o")
CARGO_TARGET_DIR="$project/target" CARGO_ENCODED_RUSTFLAGS="$flags" "$cargo" build --release --locked --target "$target"
pizza_exe="$project/target/$target/release/insert-pizza.exe"

out="$project/target/windows"
folder="$out/Insert Pizza"
rm -rf "$out"
mkdir -p "$folder/mame/language" "$folder/licenses"
cp "$pizza_exe" "$folder/Insert Pizza.exe"
cp "$sdl_dll" "$folder/SDL3.dll"
cp "$mame_dir/mame.exe" "$folder/mame/mame.exe"
for part in plugins bgfx artwork samples; do
    cp -R "$mame_dir/$part" "$folder/mame/"
done
# MAME's own menus, in the languages Insert Pizza speaks.
for language in French Spanish Japanese; do
    cp -R "$mame_dir/language/$language" "$folder/mame/language/"
done

# Nothing may come from outside the folder but Windows itself.
left=$(for file in "$folder/Insert Pizza.exe" "$folder/SDL3.dll" "$folder/mame/mame.exe"; do
    "$tools-objdump" -p "$file" | sed -n 's/^[[:space:]]*DLL Name: //p'
done | sort -u | grep -viE '^(api-ms-win-[a-z0-9-]+|advapi32|bcryptprimitives|combase|comctl32|dinput8|gdi32|imm32|kernel32|msvcrt|ntdll|ole32|oleaut32|opengl32|setupapi|shcore|shell32|shlwapi|user32|userenv|version|winmm|ws2_32|wsock32|sdl3)\.dll$' || true)
if [ -n "$left" ]; then
    echo "Needs DLLs that are not in the folder or in Windows:" >&2
    echo "$left" >&2
    exit 1
fi
# The MAME in the folder is the expected version.
if ! LC_ALL=C grep -aq "$mame_version ($mame_tag)" "$folder/mame/mame.exe"; then
    echo "The MAME in the folder is not $mame_version" >&2
    exit 1
fi

# Licenses: Insert Pizza is GPL-3.0-or-later, MAME GPL-2.0-or-later with
# portions BSD-3-Clause, SDL zlib, the fonts OFL.
cp LICENSE "$folder/licenses/LICENSE.txt"
cp THIRD-PARTY-NOTICES.md "$folder/licenses/THIRD-PARTY-NOTICES.md"
cp "$mame_dir/COPYING" "$folder/licenses/MAME-COPYING.txt"
cp "$sdl_dir/LICENSE.txt" "$folder/licenses/SDL-LICENSE.txt"
cp assets/*OFL*.txt "$folder/licenses/"
cat > "$folder/licenses/README.txt" <<NOTE
Insert Pizza includes MAME $mame_version for Windows, the official build from
mamedev.org, unchanged, licensed under the GNU General Public License version 2
or later (MAME-COPYING.txt), with portions under the 3-clause BSD license. Its
source code: https://github.com/mamedev/mame/tree/$mame_tag. The libraries
built into MAME (FLAC, zlib, zstd, SQLite, PortMidi, libjpeg, pugixml,
utf8proc, Lua...) keep their own licenses, in the 3rdparty folder of that
source. MAME is a registered trademark of Gregory Ember; Insert Pizza is not
affiliated with the MAME team.

SDL $sdl_version (zlib license, SDL-LICENSE.txt): https://libsdl.org
Fonts: Press Start 2P and DotGothic16, SIL Open Font License 1.1.
NOTE

zip="$project/target/Insert-Pizza-Windows.zip"
rm -f "$zip"
(cd "$out" && zip -qrX9 "$zip" "Insert Pizza")
printf 'Insert Pizza %s with MAME %s and SDL %s, for 64-bit Windows 10 or later\n' "$version" "$mame_version" "$sdl_version"
du -h "$zip" | cut -f1 | xargs printf 'Package: %s (%s)\n' "$zip"
