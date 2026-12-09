# NES, Famicom and Famicom Disk System games, with little work for each frame

nesemu plays games for the Nintendo Entertainment System, the Famicom and the Famicom Disk System,
from America, Japan and Europe, and for the Dendy. It opens `.nes`, `.fds` and `.qd` files, or a
`.zip` with one in it. No BIOS file is needed: disk games boot with our
[clean-room 6502 FDS BIOS](hw/fds-bios.md).

Most cartridge and disk games run. [Using nesemu](using.md) has the keys and the settings, and
[Status](status.md) says what works and what does not.

## Where it comes from

nesemu is ported to Rust from [Nestopia](https://gitlab.com/jgemu/nestopia), by Martin Freij, the
Nestopia UE contributors and Rupert Carmichael. The processor, picture, sound and most cartridge
boards come from it, and nesemu rests on its authors' research.
[The credits](../ATTRIBUTION.md) say what was ported, from which commit, and what else helped.

All 147 tests of AccuracyCoin pass, as they do on its base. They are for NTSC and the simplest
kind of cartridge.

## What we added

- **Much less work for each frame, with the same output.** Each part of the console is left alone
  until something could see what it does. Whole lines of the picture are drawn at once, lines that
  did not change are kept, and loops that only wait are passed. The fast core was compared with
  the one before it over more than ten million frames of movies, and each frame's memory, picture,
  sound and state were the same. In another test, six of 2,379 games differed. Both
  causes were fixed, and those six are the same now. The whole test was not run again. [Performance](performance.md) explains each change, and
  [Testing](testing.md#what-was-compared-for-the-change-that-made-the-core-fast) has the results.
- **Only safe Rust.** The core has no `unsafe` code, makes no machine code, and needs no special
  kind of processor.
- **More boards, and fixes to them.** There are [136 mappers](hw/mappers.md), with those of many unlicensed
  games, VRC7 FM sound via `forge-ym2413` with clean-room YM2413 patches, and the
  [Famicom Disk System](hw/fds.md) with wavetable sound, disk saves and our own
  [clean-room 6502 FDS BIOS](hw/fds-bios.md). Where documentation or games show that the hardware
  does something else than the base, nesemu follows the hardware.
  [Each difference](hw/differences.md) is listed with its reason.
- **Four players without a setting,** for games made for them, with the NES's or the Famicom's adapter. There
  are also a light gun, a Power Pad, a paddle and the Famicom keyboard.
- **Games that were run to their end.** Tool-assisted movies from the community are played back as tests.
  In eleven releases of ten games, [the ending was seen](testing.md#games-that-were-run-to-their-end).
- **Games run in a lab.** Agents and people run whole collections without a window, measure whether
  games answer their controls, and look at the pictures. What each game did is
  [public](https://emuforge.org/emulators/nesemu/compatibility/).
