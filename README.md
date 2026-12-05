<p align="center">
  <img src="assets/icon.png" width="160" alt="Peppi, the Insert Pizza mascot">
</p>

<h1 align="center">Insert Pizza</h1>

<p align="center"><b>A cute 8-bit front-end for MAME, the arcade emulator.</b><br>
The arcade that runs itself, in one click. And a built-in MCP server, so AI agents can customize everything.<br>
Works on <b>Mac</b>, <b>Linux</b> (including <b>Omarchy 4.6</b>) and now <b>Windows</b>.</p>

<p align="center">
  <img src="docs/screenshots/menu.png" width="900" alt="The Insert Pizza game menu">
</p>

## What is it?

Insert Pizza is a front-end for [MAME](https://www.mamedev.org), the arcade emulator: it turns a computer into an arcade cabinet. It opens straight into your games, starts them with MAME, and brings you back to the menu when you're done. No config files, no setup wizard, no emulator cores to pick: plug in a pad or an arcade stick and play.

Peppi, our pizza slice, keeps you company. 🍕

## Why you'll like it

- 🕹️ **Plug and play.** Keyboard, Xbox, PlayStation, Switch Pro and 8BitDo pads, arcade sticks like the X-Arcade, mouse and trackball. Insert Pizza picks the right controls by itself.
- 📺 **TV ready.** One button puts the menu and the games on your TV, sound included.
- 🎯 **The real thing.** Every game runs at its original speed, to the thousandth of a hertz. On a slower computer, Insert Pizza lightens its screen effects by itself.
- 🏆 **High scores** on every game, an attract mode when nobody plays, favorites, 2-player and vertical-screen lists, and a search you type like a high score name.
- 🤖 **Customize it with AI agents.** Insert Pizza has a built-in [MCP](https://modelcontextprotocol.io) server: connect your AI app or agent and just ask. It changes settings, reads your scores, finds out why a game won't start, and mods your games.
- 🎨 **Game mods.** Ask your AI to change a game: new texts, colors, sprites, your photo behind the game, voice lines. The game files are never touched: switch a mod off and the original game is back. Share your mods with friends as `.pizza` files.
- 🛟 **Nothing breaks.** Every change can be undone, your whole setup fits in one file, and pulling the plug mid-game loses nothing.
- 🎁 **Free games in one click.** No games yet? **Options › Get free games** downloads ten classics that the MAME team distributes for free.

<p align="center">
  <img src="docs/screenshots/title.png" width="440" alt="Attract mode, when nobody plays">
  <img src="docs/screenshots/options.png" width="440" alt="The options">
</p>

## Where does it run?

| | |
| --- | --- |
| **Mac** (Apple Silicon) | ✅ Download the app, macOS 12 or later |
| **Omarchy 4.6, Arch** | ✅ One-line install |
| **Debian, Ubuntu, Fedora** | 🧪 Install script, for versions that ship SDL3 (Debian 13, Ubuntu 25.04, Fedora 42 and newer) |
| **Raspberry Pi** | 🧪 Coming: testing on a real Pi first |
| **Windows** | 🧪 Download the app, 64-bit Windows 10 or later: new, not tried on many PCs yet |

## Install

### Omarchy 4.6 and Linux

```sh
curl -fsSL https://raw.githubusercontent.com/jystervinou/insert-pizza/main/install.sh | sh
```

It installs MAME, SDL3 and Rust with your package manager (it asks for your password), builds Insert Pizza (a few minutes the first time) and adds it to your app launcher (Super + Space on Omarchy). Run the same line again to update.

### Mac

[**Download Insert Pizza for Mac**](https://github.com/jystervinou/insert-pizza/releases/latest/download/Insert-Pizza-macOS.zip) (Apple Silicon, macOS 12 or later). Open the zip, drag **Insert Pizza** into your Applications folder and open it. MAME comes inside the app: there is nothing else to install. To update, download it again and replace the app: your games and settings stay.

<details>
<summary>Build it yourself</summary>

With [Homebrew](https://brew.sh):

```sh
brew install mame sdl3 pkgconf rust
git clone https://github.com/jystervinou/insert-pizza.git
cd insert-pizza
sh scripts/macos-app.sh
open "target/Insert Pizza.app"
```

This app uses Homebrew's MAME. `sh scripts/package-macos.sh` makes the downloadable one, with MAME inside.
</details>

### Windows

[**Download Insert Pizza for Windows**](https://github.com/jystervinou/insert-pizza/releases/latest/download/Insert-Pizza-Windows.zip) (64-bit, Windows 10 or later). Right-click the zip, choose **Extract All**, then open **Insert Pizza.exe** in the folder. MAME comes in the folder: there is nothing else to install. The app is not signed yet, so Windows may say it protected your PC: click **More info**, then **Run anyway**. To update, download it again and replace the folder: your games and settings stay.

This version is new and has not been tried on many PCs yet: if something goes wrong, [tell us](https://github.com/jystervinou/insert-pizza/issues).

<details>
<summary>Build it yourself</summary>

The Windows version is built on a Mac, with Rust's Windows target and the mingw-w64 tools:

```sh
brew install mingw-w64
rustup target add x86_64-pc-windows-gnu
sh scripts/package-windows.sh
```

It makes `target/Insert-Pizza-Windows.zip`, with SDL and MAME inside.
</details>

## Your games

Insert Pizza comes without commercial games. Drop the ROM files you own (MAME sets, ZIP or 7z) on its window, or use **Options › Add game files**. It checks each one with its MAME: a game that doesn't work stays in the list, greyed, and says why (a file missing, files made for another MAME version, a BIOS to add). A file for a game you already have asks before replacing it, and the old one is kept.

## Controls

| | Keyboard | Pad |
| --- | --- | --- |
| Play | Enter | A / ✕ or Start |
| Favorite | F | X / ◻ |
| Search | S | Y / △ |
| Lucky (a random game) | R | Select |
| Next list | C or Tab | Shoulder buttons |
| Options | O | Home |
| Leave a game | Esc | Hold Start + Select |

On an arcade panel, hold **Start + Coin** to leave a game. F11 switches to full screen.

## Connect your AI

Insert Pizza speaks [MCP](https://modelcontextprotocol.io), the standard way for AI apps to use tools.

- **On the same computer:** add `insert-pizza mcp` as an MCP server in your AI app.
- **Over your home network:** **Options › AI assistant › Network access**. Open the address it shows in a browser: it explains how to connect each app. The address carries a secret code, and access stays off until you turn it on.

Then ask things like:

- *"Why doesn't this game start?"*
- *"What's my best score?"*
- *"Make the ghosts pink."*
- *"Put my cat's photo behind the game."*

## FAQ

**Is it free?**
Yes. Insert Pizza is free software, under the GPL-3.0.

**Are games included?**
No. Bring the games you own, or get the free ones from the options.

**Why only MAME?**
One emulator, done right. MAME plays each game exactly like the original board, there is nothing to choose or tune, and every MAME update brings its fixes.

**Do I need an AI?**
No. The menu does everything a player needs. The AI is there to go further: tune, repair, mod.

**Can a mod break my games?**
No. Mods are applied in memory while the game runs; the game files never change. Press **M** on a game to see its mods and switch them off: the original game is back.

**What is a `.pizza` file?**
A mod someone shared with you: changes, pixel pictures and short sounds, nothing that runs. Drop it on the Insert Pizza window to add it.

**Can I switch the cabinet off at the wall?**
Yes, even mid-game. Insert Pizza writes its files safely and repairs a half-written save at the next start.

**Where are my settings?**
`~/Library/Application Support/Insert Pizza` on a Mac, `~/.local/share/insert-pizza` on Linux. **Options › My data** shows what is in it and what to keep, and saves everything (settings, favorites, scores, saves, controls) in one file. A READ ME in that folder explains each part.

**How do I uninstall it?**
On a Mac, delete the app. On Linux, run `sh ~/.cache/insert-pizza/src/scripts/linux-install.sh --uninstall`. Both keep your games and settings, in the folders above.

## More

Build, tests, the MCP tools, how mods work: [docs/GUIDE.md](docs/GUIDE.md).

## License

Insert Pizza is free software, under the [GPL-3.0-or-later](LICENSE). It uses [MAME](https://www.mamedev.org) (GPL-2.0-or-later), which the Mac app includes: see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). The fonts are under the SIL Open Font License. Game names belong to their owners. Insert Pizza is not affiliated with the MAME team.
