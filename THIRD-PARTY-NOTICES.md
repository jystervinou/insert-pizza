# Third-party notices

## MAME

The macOS app of Insert Pizza bundles MAME 0.289 for macOS, as built by [sdlmame.lngn.net](https://sdlmame.lngn.net). Only its library search path is changed, so that it uses the SDL inside the app.

The Windows version bundles MAME 0.289 for Windows, the official build from [mamedev.org](https://www.mamedev.org), unchanged, in its `mame` folder.

- License: GPL-2.0-or-later, with portions under BSD-3-Clause. The full GPL text is MAME's `COPYING` file, included as `MAME-COPYING.txt` in the `licenses` folder (`Contents/Resources/licenses` in the macOS app).
- Source code: https://github.com/mamedev/mame/tree/mame0289 (the macOS build's: https://github.com/mac-a-r0ni/mame/tree/mame0289)
- MAME is a registered trademark of Gregory Ember. Insert Pizza is not affiliated with the MAME team.

## SDL

The macOS app and the Windows version also bundle SDL 3.4.22, from [SDL's own release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22), under the zlib license (`SDL-LICENSE.txt` in the `licenses` folder).
