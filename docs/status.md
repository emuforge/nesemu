# Status

What works today, and what does not. [ROADMAP.md](../ROADMAP.md) says what comes
next.

## What works

- **The console:** NTSC, PAL and Dendy, with all instructions, a picture that is as
  drawn dot by dot ([and fast](performance.md)), and all five channels of sound. All 147 tests of AccuracyCoin (commit
  `fa5e1346`) pass, as on the base. They are for NTSC and mapper 0.
- **Games:** [136 mappers](hw/mappers.md) and the [Famicom Disk System](hw/fds.md) with our
  [clean-room 6502 FDS BIOS](hw/fds-bios.md). Cartridge mappers are all that the lab's list needs,
  but for five unlicensed releases. Games for other boards do not start. Some of their boards lack
  speech or a device, as below.
- **Controllers:** two, [four with the NES's or the Famicom's
  adapter](hw/input.md#four-players), a light gun, a Power Pad, a paddle and the Famicom keyboard: what the
  header says, or what the menu says.
- **The app:** it opens a `.nes`, `.fds` or `.qd` file, or a `.zip` with one. It has a menu,
  settings (including disk side switching for FDS games), buttons that can be changed, fullscreen,
  screenshots, fast forward and ten savestate slots with pictures. Most of that is forge's, and
  works as in xbemu. The menu can choose NTSC, PAL or Dendy.
  It was run on Linux with Wayland and with X11, and on macOS 27 with Metal (an Apple M2, and the
  Intel build under Rosetta), where a person played with an Xbox controller. Gamepads were not
  tried in the menu. Older versions of macOS than 27 were not run. The Windows x86-64 build and
  libretro core were verified on Windows 11 (tests, CLI, `--core`, `forge-libretro-check`, and a
  clean Windows 11 install without Visual C++ redistributables); interactive hardware GPU and
  gamepad testing on Windows has not been run yet.
- **Savestates** are checked on games, and
  [older ones are still read](savestates.md). A state has the game's save in it too.
- **The reset button** is in the core (`Nes::reset`), and memory stays. The app's
  `Reset game` turns the console off and on.

A game is known by what is in it. Its header is believed, but for one list of games [for
four players](hw/input.md#four-players).
[What each game did](https://emuforge.org/emulators/nesemu/compatibility/) is on
emuforge.org. **In game** means that the directions worked there, and **playable** that a movie
[ran it to its end](testing.md#games-that-were-run-to-their-end). Nobody played those games
for this: an agent looked at their pictures.

## What is missing

| What | Which games it is for |
|---|---|
| Jaleco's speech | [a few, and their other sound is there](hw/apu.md#cartridges-with-sound) |
| Famicom devices, such as paddles, mats, the keyboard's data recorder and the tablet | [those made for them](hw/input.md#what-is-not-emulated) |
| A barcode reader (Datach), and a microphone (Karaoke Studio) | their games start |
| A list of wrong headers | [a few games](hw/files.md#when-the-header-is-wrong) |
| Mapper 185 without a submapper | files in the old format |
| UNIF and headerless cartridge files | all of them |
| Rewind, and published builds for ARM Linux or musl | |

**Some differences from the base are not explained,** and some things that the
hardware does are not known. Both are with
[the differences](hw/differences.md#what-is-not-known).

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

| | Missing |
|---|---|
| 1. The interface | all of it: it comes with this core |
| 2. One binary | libretro is a second library beside the program (`apps/nesemu-libretro`), and not the same file; forge's wrapping for one file is not there yet |
| 3. Stands alone, steps aside | the app is the only mode |
| 4. Button mapping | the menu can change every button, but the mapping is the app's own (`controls.txt`), and is the same for all games, gamepads and players |
| 5. The base and settings | parts of the base ([Features](features.md)). The list of settings is the app's, and no front end can read it |
| 8. Pure and lean | its one extra, the palettes, is built into the app and does nothing until it is chosen. There is no speed standard, and no command that measures it |
| 9. Proof | the lab (`apps/nesemu-lab`) plays back no movies itself and has no live sessions, and the accuracy run is not in CI |

Commandments 6, 7 and 10 are followed so far, and have to stay so.
