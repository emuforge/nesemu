# Features

nesemu has the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
that every emuforge core has, and emulates the Nintendo Entertainment System's hardware. **State** is
*done*, *started*, *planned*, *to be surveyed*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| One binary with standard wrapping: standalone, `--core`, C API and libretro | started: libretro, from forge, as a second library beside the program ([using it](using.md#in-a-libretro-front-end)) |
| A game from its file on the command line, and the base's options | done |
| The menu overlay, from forge: pause, savestates, controls, settings, reset and quit | done |
| Window and fullscreen, aspect ratio, VSync, frame rate on screen, screenshots | done |
| Sound and volume | done, with volume on the command line only |
| Gamepads on every port, plugged in at any time, and the keyboard | done, for standard controllers |
| Standard button mapping, with every control able to be mapped again | started: every button in the menu, with the app's own mapping |
| The console's own saves | done, for battery memory |
| Ten savestate slots for each game, with pictures, and starting from a state | done |
| Settings kept between runs, and changed while a game runs | done |
| Rewind and fast forward, from forge | started: fast forward, in the app |
| What the base has for some consoles (3D picture options, widescreen, rumble, disc speed, CPU choice, host performance) | to be surveyed |

## The console's hardware

| Hardware | State |
|---|---|
| The usual file formats, with and without added headers | planned |
| Each region (NTSC, PAL and Dendy) | done: as the header says, or as the menu does |
| Each cartridge type and special chip, or kind of disc, named here | to be surveyed |
| Each controller and other device, named here | to be surveyed |

## Extras

Everything else is an
[extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras):
an optional crate that plugs in. The plug points that nesemu has are named here.
Playing back movies to test the core is the lab's work.

| Extra | What it does | How it plugs in |
|---|---|---|
| Palettes (`extras/palettes`) | the base's palettes by name, and the player's own `.pal` files ([using](using.md#palettes)) | the app's colours for the picture's 512 numbers, and its setting "Palette", a setting of files. It is in every build that is published; `--no-default-features` leaves it out ([development](development.md)) |
