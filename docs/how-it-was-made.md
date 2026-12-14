# How it was made

nesemu is a safe-Rust port of Nestopia JG extended with hardware fixes, a high-speed catch-up
execution model, a clean-room 6502 Famicom Disk System BIOS, and clean-room VRC7 FM synthesis.
This page separates owner decisions from agent work, traces how the emulator was built and
verified, and states what those checks can and cannot show.

## Owner decisions and agent work

| Area | Owner decided | Agents did |
|---|---|---|
| Base and license | Port from Nestopia JG (`libretro/nestopia`, GPL-2.0-or-later) under GPL-3.0-or-later; never contact upstream; keep full attribution in [Attribution](../ATTRIBUTION.md) | Audited all 623 source files in `source/core` for license headers and documented the exact base commit |
| Safety and portability | `#![forbid(unsafe_code)]` across every crate; no JIT or platform-specific assembly | Ported CPU, PPU, APU, FDS hardware, and 136 mappers in safe Rust |
| Clean-room FDS BIOS | Never ship, disassemble, or copy Nintendo's FDS BIOS; build a pure-Rust 6502 replacement from public documentation and `forge-firmware` boundary watching on the owner's own dump | Wrote the in-Rust 6502 assembler, original 8x8 1BPP font, public ABI routines, and refined boundary mismatches across retail FDS images |
| VRC7 FM sound | Do not copy VRC7 instrument ROM dumps; use `forge-ym2413` with clean-room guessed YM2413 patches (`forge-opll-patches`) | Integrated `forge-ym2413` and `forge-opll-patches` into the mapper and audio mixer |
| Palette and extras boundary | Keep core pure with measured NTSC/PAL/Dendy colours; place named palettes, filters, overclock, overscan, autofire, and HDNes packs in optional default-built extras | Implemented `crates/nesemu-core/src/palette.rs`, `extras/palettes`, `extras/hdnes`, and wired shared `forge-extra-*` crates |
| Multi-platform delivery | Publish standalone apps, libretro/`forge-c` cores, and WebAssembly via `emuforge/forge` | Wired `apps/nesemu`, `apps/nesemu-libretro`, `apps/nesemu-wasm`, `apps/nesemu-dev`, `apps/nesemu-lab`, and CI workflows |

## Build order and verification

1. **License check and core port.** Before writing Rust code, the base Nestopia JG commit
   (`349bc90ce4963b73120104590b3d6d893c9df8ce`) was audited for GPL-2.0-or-later licensing. The
   6502 CPU, 2C02/2C07 PPU, APU, and initial mappers were ported to `crates/nesemu-core` and
   checked against Nestopia and AccuracyCoin.
2. **Mapper expansion and hardware fixes.** Board support grew to 136 mappers (covering licensed
   and many unlicensed boards). Where NESdev documentation or hardware behavior disagreed with
   the base, nesemu followed hardware and recorded each deviation with sources in
   [Where it differs from its base](hw/differences.md).
3. **Equivalence-verified performance pass.** Lazy catch-up scheduling, scanline batch drawing,
   unchanged-line caching, and wait-loop skipping were added while keeping exact frame output.
   Every optimization was checked with `nesemu-dev verify`, `nesemu-dev reload`, `--features shadow`
   dot-for-dot comparisons, and TAS movie playback ([Performance](performance.md),
   [Testing](testing.md)).
4. **Famicom Disk System and clean-room 6502 BIOS.** RAM Adapter hardware, disk timing, and
   wavetable sound were implemented first. Then `crates/nesemu-core/src/fds/bios.rs` was written
   from scratch from the NESdev Wiki specification with an original 8x8 1BPP font and refined
   through `forge-firmware` boundary watching (`nesemu-dev compare` and `handoff`, strictly behind
   the off-by-default `firmware` Cargo feature); see [Clean-room FDS BIOS](hw/fds-bios.md).
5. **Measured colours and default-built extras.** The core's own palette was derived directly from
   published NTSC voltage/phase measurements and SMPTE 170M decoding. Named palettes and user
   `.pal` files moved into `extras/palettes`, followed by `extras/hdnes` and shared `forge-extra-*`
   crates (overscan, NTSC video filters, scanline overclock and no-sprite-limit, autofire).
6. **Front ends and cross-platform releases.** `apps/nesemu` moved onto `forge-app`,
   `apps/nesemu-libretro` exposed both libretro and `forge-c` v0.2 APIs, `apps/nesemu-wasm`
   targeted zero-import `wasm32`, and CI expanded to Linux (x86-64/arm64, glibc/musl), universal
   macOS, iOS, Windows, Android, and WebAssembly.

## What this can and cannot show

- **Verified:** Deterministic unit tests, `forge-state` layout and round-trip checks, AccuracyCoin
  NTSC accuracy tests, frame-by-frame hash equivalence across optimizations, and TAS movie
  playback runs are reproducible on any machine with the corresponding test files.
- **Not verified everywhere:** CI builds and runs unit tests without game ROMs or interactive
  GPUs/gamepads. Interactive gamepad, audio, and display testing on every OS version and GPU
  driver cannot be proven by headless CI alone, and live per-game outcomes belong in the
  [compatibility database](https://emuforge.org/emulators/nesemu/compatibility/).

See [Attribution](../ATTRIBUTION.md) for full credits and licenses, and emuforge's
[porting guide](https://github.com/emuforge/harness/blob/main/guides/porting.md) and
[firmware guide](https://github.com/emuforge/harness/blob/main/guides/firmware.md) for the process
followed here.
