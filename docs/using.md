# Using nesemu

## Starting a game

Builds for Linux (x86-64), macOS (universal, macOS 12 or later), Android (arm64) and WebAssembly
are on the [releases page](https://github.com/emuforge/nesemu/releases), one for each commit.
On Linux, a download has to be made executable first:

```
chmod +x nesemu-*.AppImage
./nesemu-*.AppImage game.zip
```

Starting the app with no arguments (or opening it from a desktop menu, the Finder or the Dock)
opens the system's file picker to choose a game.

**On a Mac** (macOS 12 or later), unzip the universal release (`nesemu-*-universal-macos.zip`) to
get `nesemu.app`, or build it yourself with forge's `release/build-macos.sh`
([development](development.md#a-release-build)). It is signed ad hoc and not notarized, so the
first time macOS asks you to allow it, in System Settings, Privacy & Security. While it is in
front, a gamepad's home button opens nesemu's menu, and not the system's.

A game is a `.nes`, `.fds` or `.qd` file, or a `.zip` file with one in it. It is only read. For
cartridges, the [header](hw/files.md) says which board it has, which console it is for, and what is
plugged in. **When a header is wrong, the game can look wrong or not start.** FDS disk games boot
directly with our [clean-room FDS BIOS](hw/fds-bios.md).

## Keys

| Key | What it does |
|---|---|
| Arrows, or `W` `A` `S` `D` | the D-pad |
| `X`, `Z` | A, B |
| `Enter`, `Backspace` | start, select |
| `F1`, `Escape`, or a gamepad's guide button | the menu |
| `F2`, `F4` | save a state, load a state |
| `F6`, `F7` | choose the state's slot |
| `Tab`, held | fast forward |
| `F11`, `Alt`+`Enter`, or a double click | fullscreen |
| `F12` | a screenshot |

There is no double click while the mouse is a light gun or a paddle.

On a gamepad, the D-pad or the left stick is the D-pad, the right button is A and
the bottom one is B. Up to four gamepads can be used, and plugged in at any time: each is
the next player's. A game for four players [needs no setting](hw/input.md#four-players).
**The menu can change every button of a controller,** and the keys for the first
player. It writes `controls.txt`, and deleting that file gives the defaults back.

## Settings

The menu has all of them, and keeps them in `settings.txt`.

| Setting | Values |
|---|---|
| Fullscreen, VSync, Show FPS | on or off. VSync is off at first, as a console's rate is not quite a screen's |
| Aspect | 4:3, with square dots, or the whole window |
| Volume | 0 to 100% |
| Region | what the header says (Auto), NTSC, PAL or Dendy. **It is used after a reset** |
| Plugged in | what the header says (Auto), two or four controllers (with the NES's or the Famicom's adapter), a light gun, a Power Pad or a paddle |
| Square dots | with the aspect "Square", how wide a dot is for its height: 1:1, or 8:7 as on an NTSC television |
| Palette | nesemu's own colours, one of the base's palettes, or a `.pal` file of yours ([below](#palettes)) |
| Disk side | for FDS games: Disk 1 Side A/B, Disk 2 Side A/B, or Ejected |

The aspect "8:7" of older builds is now "Square" with 8:7 dots, and has to be chosen
again. Other settings, controls, saves and states are used as they were.

`Reset game` turns the console off and on.

## Palettes

**nesemu's own colours** are the first choice: what a television makes of the console's
signal, computed from measurements ([how](hw/ppu.md#colours)). The others are an extra, which
every build that is published has:

- **The base's palettes, by name:** Royaltea; the base's decoder as CXA2025AS (US), CXA2025AS
  (JP), Consumer, Canonical and Alternative; RGB, the arcade PPU's; PAL; FirebrandX's Digital
  Prime, Magnum, Smooth V2, Composite Direct, PVM-style D93, NTSC hardware and NES Classic
  (fixed); and the Wii Virtual Console's, restored and as it was.
- **Your own:** put `.pal` files in the folder `palettes` of the data folder
  (`~/.local/share/nesemu/palettes` on Linux; nesemu makes it). They come after the others in
  the menu, by their names, the next time a game is opened. A file has 64 colours (192 bytes),
  whose tints nesemu makes as the base does, or all 512 (1,536 bytes). One that cannot be used
  leaves nesemu's own colours, and the log says why.

The choice is kept by its name, so a file is the same file when others are added.

## A light gun, a Power Pad or a paddle

With `Plugged in` on Auto, a game whose header names one of these gets it. Choose it
yourself when the header does not name it.

| Device | How to use it |
|---|---|
| Light gun | point with the mouse. The left button is the trigger, and the right one shoots beside the screen |
| Paddle | move the mouse. Its left button is the paddle's |
| Power Pad | `7` `8` `9` `0`, `U` `I` `O` `P` and `J` `K` `L` `;` are its three rows |

[Controllers and other devices](hw/input.md) has what is not emulated. Without its
device, a game can wait for it, or ignore what you press.

## Saves and savestates

- **A game's own saves** are what a battery would have kept. They are written while
  you play, and again when you quit.
- **A savestate** is the whole console. There are ten slots for each game, and the
  menu shows their pictures. Start from one with `--state`.

**A savestate has the game's save in it too.** When that differs from the save you
have, the save is first copied beside itself as `<id>.before-state-<n>.sav`, and the
last ten copies are kept. A state from another game, from the other kind of
console, or with damage in it is refused, and the game goes on as it was.

On Linux, all of this is in `~/.local/share/nesemu`, and on macOS in
`~/Library/Application Support/nesemu`. Use `--data-dir` for another
folder.

## In a libretro front end

nesemu is also a libretro core, for RetroArch and other libretro front ends. It is the library
beside the program (`libnesemu_libretro.so` on Linux, `libnesemu_libretro.dylib` in the
macOS app), and this puts it, with its `.info`, in the
front end's folder of cores:

```
nesemu --install-libretro ~/.config/retroarch/cores
```

There, the front end has the window, sound, gamepads and menu. nesemu's settings are its core
options. The RetroPad is the standard pad, by position: its B, at the bottom, is the NES's B, and
its A, on the right, is the NES's A. A light gun, a Power Pad or a paddle cannot be used through
libretro yet. A game's own saves are in the front end's save folder, in `nesemu/saves`, as the app
keeps them in its own folder. Savestates are the front end's. The palette is a core option. Your
own `.pal` files are in `nesemu/palettes` there too, or in the system folder's `nesemu/palettes`
when the front end gives no save folder before a game is loaded (RetroArch does not): the log
names the folder. The front end reads them once, when it loads the core.

## NTSC, PAL and Dendy

With `Region` on Auto, a game runs on a PAL console or on a Dendy when its NES 2.0
header says that it is for that one alone. It then has 50 frames a second instead of
60. Any other game runs on an NTSC console, and **so does a PAL game with an old
header: it plays about a fifth too fast**. Set `Region` to PAL for it, and reset the
game. A savestate can only be used on the kind of console that it is from.
[NTSC, PAL and Dendy](hw/regions.md) has the details.

## When something is wrong

| What you see | What it can be |
|---|---|
| The game does not start, and a mapper is named | [its board](hw/mappers.md) is not emulated |
| The picture scrolls or repeats wrongly | the header can have the name tables the other way around |
| It plays too fast, with sound too high | a PAL game with an old header: set `Region` to PAL, and reset the game |
| It ignores what you press | it may need a device that is not emulated, or another one in `Plugged in` |
| *Kyuukyoku Harikiri Koushien* stops at a message | it has just made its save: quit, and start it again |

To report something else, see the
[harness](https://github.com/emuforge/harness/blob/main/guides/playbooks/report.md).
Say which build it was (`--version`) and which game. Never attach the game.
