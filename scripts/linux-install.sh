#!/bin/sh
# Install Insert Pizza for the current user on Linux: Omarchy and Arch first,
# Debian, Ubuntu and Fedora too. It builds this checkout, then puts the
# program in ~/.local/bin and a menu entry with its icon in ~/.local/share.
# Games, settings and scores live in ~/.local/share/insert-pizza and are
# never touched, not even by --uninstall.
#
#   sh scripts/linux-install.sh              install or update
#   sh scripts/linux-install.sh --uninstall  remove the program and menu entry
set -eu

cd "$(dirname "$0")/.."
bin="$HOME/.local/bin/insert-pizza"
icon="$HOME/.local/share/icons/insert-pizza.png"
entry="$HOME/.local/share/applications/insert-pizza.desktop"
# Where an install from before the new name put them.
old_bin="$HOME/.local/bin/lastcoin"
old_icon="$HOME/.local/share/icons/lastcoin.png"
old_entry="$HOME/.local/share/applications/lastcoin.desktop"

has() { command -v "$1" >/dev/null 2>&1; }
pads=""

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$bin" "$icon" "$entry" "$old_bin" "$old_icon" "$old_entry"
  has update-desktop-database && update-desktop-database "$HOME/.local/share/applications" || true
  echo "Insert Pizza removed. Your games and settings stay in ~/.local/share/insert-pizza."
  exit 0
fi

# What it needs: MAME, SDL3 and a Rust toolchain to build.
if has pacman; then
  # Arch and Omarchy. --needed skips what is already there; Rust only when
  # there is none, since the rust package would replace an installed rustup.
  rust=""
  has cargo || has rustup || rust="rust"
  # Controller rules (DualSense, DualShock, Switch Pro, 8BitDo...): the package
  # Omarchy's own gaming installers add. It lives in multilib, which Omarchy
  # turns on; elsewhere it is skipped and controllers still work, more simply.
  pacman -Si steam-devices >/dev/null 2>&1 && pads="steam-devices"
  # INSERT_PIZZA_YES=1 (set by install.sh when there is no terminal): no questions.
  yes=""
  [ -n "${INSERT_PIZZA_YES:-}" ] && yes="--noconfirm"
  sudo pacman -S --needed $yes mame sdl3 pkgconf base-devel $rust $pads || {
    echo "Could not install what Insert Pizza needs. Update the system first"
    echo "(Omarchy: menu > Update > Omarchy; Arch: sudo pacman -Syu), then run this again."
    exit 1
  }
elif has apt-get; then
  sudo apt-get install -y mame libsdl3-dev pkg-config build-essential curl
elif has dnf; then
  sudo dnf install -y mame SDL3-devel pkgconf-pkg-config gcc curl
else
  echo "Install MAME, SDL3 (with its development files), pkg-config and Rust, then run this again."
fi

# Debian and Fedora ship an old Rust: use rustup's when cargo is missing or too old.
cargo_ok() { has cargo && cargo --version | awk '{ split($2, v, "."); exit !(v[1] > 1 || v[2] >= 85) }'; }
if ! cargo_ok; then
  if ! has rustup; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  fi
  . "$HOME/.cargo/env"
fi

cargo build --release

install -Dm755 target/release/insert-pizza "$bin"
install -Dm644 assets/icon.png "$icon"
# An install from before the new name: its command stays, as a link to the
# new one, so whatever starts it keeps working; its menu entry and icon
# give way to the new ones.
if [ -e "$old_bin" ] || [ -L "$old_bin" ]; then
  ln -sf insert-pizza "$old_bin"
fi
rm -f "$old_icon" "$old_entry"
mkdir -p "$(dirname "$entry")"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Insert Pizza
GenericName=Arcade
Comment=Play arcade games with MAME
Exec=$bin
Icon=$icon
Terminal=false
Categories=Game;Emulator;
StartupWMClass=insert-pizza
EOF
has update-desktop-database && update-desktop-database "$HOME/.local/share/applications" || true

echo
echo "Insert Pizza is installed. Open it from your app launcher (Super + Space on Omarchy),"
echo "or run: $bin"
[ -n "$pads" ] && echo "A controller already plugged in? Unplug it and plug it back once."
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "(~/.local/bin is not in your PATH: use the app launcher or the full path above.)" ;;
esac
