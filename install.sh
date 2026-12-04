#!/bin/sh
# Insert Pizza: arcade games with MAME, looked after by your AI.
# One-line install (Omarchy, Arch, Debian, Ubuntu, Fedora):
#
#   curl -fsSL https://raw.githubusercontent.com/jystervinou/insert-pizza/main/install.sh | sh
#
# It downloads the source, then runs scripts/linux-install.sh from it, which
# installs MAME, SDL3 and Rust with your package manager (it asks for your
# password), builds Insert Pizza and adds it to your app launcher. Run it again
# to update. Your games, settings and scores stay in ~/.local/share/insert-pizza.
#
# For tests: INSERT_PIZZA_TARBALL=/path/to/source.tar.gz uses a local tarball
# shaped like GitHub's (one top folder), and INSERT_PIZZA_YES=1 answers yes to
# the package manager.
set -eu

REPO="${INSERT_PIZZA_REPO:-jystervinou/insert-pizza}"
BRANCH="${INSERT_PIZZA_BRANCH:-main}"

# Everything runs from main, called on the last line: piped into sh, the
# script is then read whole before anything starts.
main() {
  say() { printf '\033[1;35m🍕 %s\033[0m\n' "$*"; }
  fail() { printf '\033[1;31m%s\033[0m\n' "$*" >&2; exit 1; }
  command -v tar >/dev/null 2>&1 || fail "tar is missing: install it, then run this again."

  if [ "$(uname -s)" != "Linux" ]; then
    fail "This installer is for Linux. On a Mac, download the app from https://github.com/$REPO/releases"
  fi
  if [ "$(id -u)" = "0" ]; then
    fail "Run this as your own user, not root: it asks for your password when it needs it."
  fi

  home="${XDG_CACHE_HOME:-$HOME/.cache}/insert-pizza"
  mkdir -p "$home"
  download=$(mktemp -d "$home/download.XXXXXX")
  trap 'rm -rf "$download"' EXIT INT TERM

  if [ -n "${INSERT_PIZZA_TARBALL:-}" ]; then
    say "Using the local source $INSERT_PIZZA_TARBALL"
    cp "$INSERT_PIZZA_TARBALL" "$download/source.tar.gz"
  else
    command -v curl >/dev/null 2>&1 || fail "curl is missing: install it, then run this again."
    say "Downloading Insert Pizza ($REPO, $BRANCH)..."
    curl -fsSL "https://codeload.github.com/$REPO/tar.gz/refs/heads/$BRANCH" -o "$download/source.tar.gz" ||
      fail "Could not download https://github.com/$REPO. Check your connection, then run this again."
  fi
  # -m: the files get today's date, so the kept build sees them as new even
  # when the commit is older than the last install.
  tar -xzmf "$download/source.tar.gz" -C "$download"
  rm -f "$download/source.tar.gz"
  top=$(find "$download" -mindepth 1 -maxdepth 1 -type d | head -n 1)
  [ -n "$top" ] && [ -f "$top/scripts/linux-install.sh" ] || fail "The download does not look like Insert Pizza's source."

  # Keep the previous build: an update then only rebuilds what changed.
  if [ -d "$home/src/target" ]; then
    mv "$home/src/target" "$top/target"
  fi
  rm -rf "$home/src"
  mv "$top" "$home/src"

  say "Installing what Insert Pizza needs (MAME, SDL3, Rust), then building it."
  say "The first build takes a few minutes: time for a slice."
  cd "$home/src"
  # The package manager may ask questions: they go to the terminal, not to
  # this script's pipe.
  if [ -z "${INSERT_PIZZA_YES:-}" ] && (: </dev/tty) 2>/dev/null; then
    sh scripts/linux-install.sh </dev/tty
  else
    INSERT_PIZZA_YES=1 sh scripts/linux-install.sh </dev/null
  fi
  say "Ready! Find Insert Pizza in your app launcher (Super + Space on Omarchy). Have fun!"
}

main "$@"
