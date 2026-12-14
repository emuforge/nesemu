# NES, Famicom and Famicom Disk System games, with little work for each frame

nesemu plays games for the Nintendo Entertainment System, the Famicom, and the Famicom Disk
System across NTSC, PAL, and Dendy consoles. It opens `.nes`, `.fds`, and `.qd` files, or a
`.zip` containing one. For Famicom Disk System games, **no FDS BIOS file is needed:** disks boot
directly with nesemu's built-in [clean-room 6502 FDS BIOS](hw/fds-bios.md).

Builds are published for Linux (x86-64 and arm64, glibc and musl), macOS (universal), iOS
(arm64), Windows (x86-64), Android (arm64), and WebAssembly, as standalone apps, libretro /
`forge-c` cores, and a zero-import Wasm core. [Using nesemu](using.md) has the controls and
settings, and [Status](status.md) says what is implemented and where the gaps are.

## Where it comes from

nesemu is ported to Rust from [Nestopia JG](https://gitlab.com/jgemu/nestopia) (via
`libretro/nestopia`), by Martin Freij, the Nestopia UE contributors, and Rupert Carmichael. The
processor, picture, sound, and most cartridge boards come from it, and nesemu rests on its
authors' research. [Attribution](../ATTRIBUTION.md) lists what was ported, from which commit, and
what else helped.

## What we added

- **Much less work for each frame, with identical output.** Each part of the console runs lazily
  until another part can observe it. Whole scanlines are drawn in batches, unchanged lines are
  cached, and wait loops are skipped. Frame-by-frame hash verification (`verify`, `reload`, and
  `--features shadow` dot-for-dot checks) confirms exact equivalence across optimizations
  ([Performance](performance.md), [Testing](testing.md)).
- **100% safe Rust.** Every crate enforces `#![forbid(unsafe_code)]`, emits no machine code, and
  runs across native desktop, mobile, and WebAssembly targets.
- **136 mappers, clean-room FDS BIOS, and VRC7 FM sound.** Cartridge support spans
  [136 mappers](hw/mappers.md) (including many unlicensed boards), VRC7 FM audio via
  `forge-ym2413` with clean-room YM2413 patches, and the [Famicom Disk System](hw/fds.md) with
  wavetable audio, persistent disk saves, and our [clean-room 6502 FDS BIOS](hw/fds-bios.md).
  Hardware-driven fixes that depart from the base are documented in
  [Where it differs from its base](hw/differences.md).
- **Measured colours and default-built extras.** The core computes NTSC, PAL, and Dendy colours
  from published voltage/phase measurements. Named palettes and user `.pal` files
  (`extras/palettes`), Mesen-style HDNes packs (`extras/hdnes`), NTSC video filters, overscan
  cropping, scanline CPU overclock (keeping audio at 100% pitch), no-sprite-limit, audio
  enhancements, and deterministic autofire plug in as optional extras ([Features](features.md)).
- **Plug-and-play controllers and peripherals.** Two or four controllers (NES Four Score and
  Famicom adapter, auto-detected or selectable), Zapper light gun, Power Pad, paddle, and
  Famicom Family Keyboard ([Controllers](hw/input.md)).
- **Automated lab and movie testing.** Tool-assisted speedrun movies and unattended lab runs verify
  behavior systematically; live per-game results are published in the
  [compatibility database](https://emuforge.org/emulators/nesemu/compatibility/).
