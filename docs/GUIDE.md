# Insert Pizza guide

Insert Pizza is a native Rust and SDL3 menu for standalone MAME (0.289 on the Mac and Windows, 0.254 or newer on Linux). It opens directly into the verified game library, starts MAME in its own process, and returns to the selected game after exit.

## Build and run

On macOS, install Rust, pkgconf, SDL3 and MAME 0.289 (`brew install mame sdl3 pkgconf rust`). On Linux, use the SDL3 development package, pkg-config, a C compiler and MAME (the distribution package is fine), or let `sh scripts/linux-install.sh` install what is missing.

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- --audit
cargo run --locked -- --windowed
```

- `sh scripts/macos-app.sh` builds `target/Insert Pizza.app`, linked against the installed SDL3 and using the installed MAME. `sh scripts/package-macos.sh` makes the self-contained `target/Insert-Pizza-macOS.zip`: it downloads MAME 0.289 for macOS from [sdlmame.lngn.net](https://sdlmame.lngn.net) and SDL's own SDL3.framework (both checked against pinned SHA-256 sums), puts them in the app with their licence files, and makes it run on Apple Silicon with macOS 12 or later.
- `sh scripts/package-windows.sh`, on a Mac with the `x86_64-pc-windows-gnu` Rust target and mingw-w64 (`brew install mingw-w64`), makes `target/Insert-Pizza-Windows.zip`: an `Insert Pizza` folder with `Insert Pizza.exe`, SDL3.dll, the official MAME 0.289 Windows build from mamedev.org in `mame/`, and the licence files. MAME and SDL's mingw build are checked against pinned SHA-256 sums. It runs on 64-bit Windows 10 or later.
- `--data-dir DIR` and `--mame PATH` choose another library or MAME build. `--demo --windowed` previews a sample library. `--audit` reports every set, including the excluded ones.
- From a checkout, games and settings live in `data/`. Elsewhere they live in `~/Library/Application Support/Insert Pizza` (macOS), `%APPDATA%\Insert Pizza` (Windows) or `~/.local/share/insert-pizza` (Linux, or `$XDG_DATA_HOME/insert-pizza`).

The tests cover ROM discovery and import, MAME XML parsing, the saved menu state, verified listings with a fixture emulator, setup files, mods and their sharing, and the data folder upgrade. The Apple Silicon smoke test uses MAME's built-in Pong and Breakout drivers.

## The library

Drop ZIP or 7z ROM archives on the window, or use **Options › Add game files** (F2): Insert Pizza copies them into `roms/` and checks them. A file for a game already in `roms/` asks first; the replaced file goes to `backups/replaced-roms/` ("don't ask again" lasts until Insert Pizza closes). F3 opens that folder for unpacked sets and CHDs; F5 rescans after adding files by hand. F6, or **Options › Get free games**, downloads the sets that the MAME team distributes for free non-commercial use (Gridlee, Robby Roto, Alien Arena, Targ, Side Trak, Spectar, Teeter Torture, Super Tank, Circus, Fax).

Every set of the library is listed, checked with the MAME build's ROM audit. A set that fails stays in the list, greyed with a TO FIX tag and the reason: files missing, files made for another MAME version, a BIOS or parent set to add, a name this MAME doesn't know (MAME matches ROM files by checksum: a file doesn't say which version it was made for). BIOS and device sets are left out. The saved audit is reused while the library and the build match; changed libraries are checked in the background, and after a new MAME version the menu says whether every game still works. Pictures go in `artwork/`, named after each game's MAME short name (PNG or JPEG); **Auto pictures** fetches them.

**Options › My data** shows where the data folder is, the games and their size, and when the setup was last copied; it also writes a READ ME into that folder that says what to keep. **Save my setup** there writes one `.insertpizza` file with the settings database, MAME's controls and configuration, favorites, high scores and saves. **Load a setup** saves the current setup first, so it can always be brought back.

## Controls and the TV

| Action | Keyboard | Pad | Arcade panel |
| --- | --- | --- | --- |
| Browse | Arrows, Page Up, Page Down | D-pad | Stick |
| Play | Enter | South, Start | Button 1, P1 Start |
| Favorite | F | West | Button 2 |
| Next list | C, Tab | Shoulders | Button 3 |
| Search | S | North | Button 4 |
| Random game | R | Select | Coin |
| Options | O | Guide | P2 Start |
| Game mods | M | | |
| Leave a game | Esc | Hold Start + Select | Hold Start + Coin |

On a computer with a TV plugged in, **FULLSCREEN** (the button that shows when the mouse moves, Cmd+Ctrl+F or F11) puts the menu on the TV, and games open on the same screen. **Options › Sound out** on AUTO sends the sound to the TV's speakers while the menu is fullscreen on it, by switching the computer's output (other apps' sound goes there too) and putting the owner's choice back afterwards.

MAME only holds the mouse for games played with a trackball, a dial or a gun (and paddles on a cabinet or with an arcade stick plugged in), so the mouse can still reach the computer's own screen. In driving games with the laptop keys, Up and Down also accelerate and brake.

A game that ran below 97% of its speed with a CRT effect gets a lighter effect from its next launch (journaled, so it can be undone). Not on a laptop running on its battery or in low power mode, which slows its own graphics chip: there Insert Pizza suggests plugging in the charger.

## Linux

`sh scripts/linux-install.sh` installs what is missing (MAME, SDL3, a Rust toolchain) with the system package manager, builds, and adds **Insert Pizza** to the app launcher (Super + Space on Omarchy). `--uninstall` removes the program and its menu entry and keeps the games and settings. `install.sh` does the same from a downloaded copy of this repository. On Arch and Omarchy, Insert Pizza runs `/usr/lib/mame/mame` directly rather than the `/usr/bin/mame` wrapper, which writes `~/.mame` on first run.

The target is Omarchy (x86_64 and ARM), whose repositories carry MAME 0.289 and SDL 3.4. Where the multilib repository is on, as on Omarchy x86_64, the script also installs `steam-devices`, the controller rules Omarchy's own gaming installers add, so DualSense, DualShock, Switch Pro and 8BitDo pads are read through hidraw; elsewhere SDL reads them through evdev.

On a Linux desktop the menu starts in a window with laptop keys, as on a Mac (F11 for full screen). A Raspberry Pi, or Linux started without a desktop, is treated as a cabinet: full screen and arcade panel keys.

`packaging/aur/` holds the `insert-pizza-git` package for the AUR.

## AI assistant

`insert-pizza mcp` serves the assistant tools over stdio on the same computer. **Options › AI assistant › Network access** serves the same tools over MCP's Streamable HTTP transport on port 8477, for any AI app on the home network. The address ends with a secret code; opening it in a browser shows how to connect each app. It is off by default, the code is kept outside saved setups, and **New secret code** locks out the old address. Cloud AI apps connect from the internet and cannot reach a home network.

Every settings change goes through the same validation as the options screen and is journaled (`undo_last_change`). `diagnose_game` explains a failed launch. `get_high_scores` decodes the tables MAME's hiscore plugin saves (and scores kept in NVRAM) with MAME's own hi2txt reader, run headless on copies of the files; the definitions for about 3,000 games come from [hi2txt-xml](https://github.com/GreatStoneEx/hi2txt-xml) (GPL-2.0), downloaded into `hiscores/` on first use and refreshed monthly. `check_game_speed` runs MAME's benchmark headless and tells whether the computer is powerful enough for a game.

## Game mods

The owner's AI can change things inside a game: texts ("HIGH SCORE" becomes "MIAM SCORE"), colors, graphics, values in memory (lives...). The ROM files are never touched: the changes are applied in memory by MAME's Lua engine while the game runs (`src/mame/mods.lua`), so switching a mod off gives the original game back.

- `inspect_game_memory` lists the game's memory regions (decrypted ROMs), CPUs, palettes and inputs, finds a text (also in the game's own letter codes) or bytes, and dumps memory or reads live memory.
- `try_game_mod` runs the game headless with the changes, can insert a coin and press START, and returns screenshots.
- `save_game_mod` keeps a mod (after checking every change does something), `switch_game_mods` turns mods off or on, `delete_game_mod` deletes one (with an automatic setup copy first).

A mod can put a picture behind the game (`backdrop`): a photo is cut to the game's screen shape, pixelated, set to 6 levels per color and dimmed. At launch it becomes a MAME layout where the game's screen is added over the picture, so the photo shows wherever the game draws black.

Photos dropped on the window (JPEG, PNG or HEIC) are kept in `pictures/` (`add_picture` also takes a file or a URL, `list_pictures` shows them). A mod can use one as a backdrop, or as a `sticker` over the game, pixelated, with a caption in the pixel font, shown for a few seconds when a trigger fires.

Voice lines (`say`) are spoken by the computer itself, offline (macOS `say`, Windows speech, `espeak-ng` on Linux), crunched to 11 kHz and 6 bits like 80s sampled voices, and stored in the mod. During play `mods.lua` writes `say <id>` lines to `logs/events.txt` and Insert Pizza plays the sound next to the game.

Triggers (`when`): once at a moment, or a number the game keeps in memory (bytes, binary or BCD, either byte order) that becomes a value, goes up, passes a multiple or changes. They wait for a coin or START, so the demo and the power-on tests do not set them off. `find_game_numbers` finds those numbers: it starts a game headless, presses buttons, copies the work RAM at a few moments and lists the numbers that went up.

Repainting the game's own graphics works on any board: `get_game` gives the driver's source for this MAME version, `view_game_graphics` draws the graphics with the game's colors (and as text rows, one character per pen), and a `draw` change paints rows, text in a pixel font or a photo with chosen pens.

Sharing: the SHARE button next to a mod (or Tab, or `export_game_mod`) writes it to a file on the desktop, like "Gridlee - Pizza Party.pizza", with its pictures and voices and never the game's own files. A friend drops that file on their Insert Pizza window (or their AI uses `import_game_mod`): the mod is added and switched on, beside their own mods, never over them. A `.pizza` file is only data (JSON): changes, pixel pictures and short sounds, no program and no paths.

Mods live in the settings database, so setups keep them. The menu marks a modded game with a chip; the chip, the M key or **Options › This game's mods** open its mods: left/right switches one on or off, FAVORITE twice deletes it (a setup copy is saved first).

## Power cuts

A cabinet gets switched off at the wall, sometimes mid-game. Insert Pizza is built for it:

- Its own files are written whole or not at all (synced temporary file, then rename), and the settings database commits with `synchronous=FULL` in WAL mode.
- Before each game it copies that game's files (MAME settings, NVRAM, high scores, controls) to `safe/<game>/`. After the game, and at the next start when the game never came back, it checks them and puts back the copy of any file left half written.
- A fresh copy of the settings database goes to `safe/` at start and after each game. If the database is damaged at start, it is set aside in `backups/damaged_*` and the newest sound copy comes back.

## Speed

MAME plays each game at its original speed, to the thousandth of a hertz (Ms. Pac-Man's board runs at 60.606 Hz, Ghosts'n Goblins' at 59.637 Hz), with the sound in step. Other front ends often bend games to the screen's 60 Hz and resample the sound: smoother, but a few percent off. On a fixed 60 Hz screen a 59.64 Hz game shows one frame twice every few seconds; a variable refresh rate screen (VRR, FreeSync, G-Sync, ProMotion) shows it perfectly.
