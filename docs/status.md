# Status

What is implemented today and what is not. [Roadmap](../ROADMAP.md) describes upcoming work. What
individual games do belongs in the
[compatibility database](https://emuforge.org/emulators/nesemu/compatibility/), never here.

## The console

| Subsystem | Crate / Module | State |
|---|---|---|
| CPU (2A03 / 2A07 6502) | `crates/nesemu-core/src/cpu.rs` | Implemented: cycle-accurate 6502 instruction set (including undocumented opcodes), NMI/IRQ/DMA timing, NTSC/PAL/Dendy dividers, wait-loop skipping |
| PPU (2C02 / 2C07) | `crates/nesemu-core/src/ppu.rs` | Implemented: NTSC, PAL, and Dendy frame timing; dot-accurate behavior with optimized scanline batching, unchanged-line caching, and measured composite colour model (`palette.rs`) |
| APU and expansion sound | `crates/nesemu-core/src/apu.rs`, `sound.rs` | Implemented: pulse 1/2, triangle, noise, DMC, frame counter, NTSC/PAL/Dendy tables; VRC6, Sunsoft 5B, MMC5, Namco 163, FDS wavetable, and VRC7 FM (`forge-ym2413` + `forge-opll-patches`) |
| Cartridge mappers | `crates/nesemu-core/src/boards.rs`, `boards/` | Implemented: [136 mappers](hw/mappers.md) covering licensed and many unlicensed boards; hardware-driven deviations documented in [Where it differs from its base](hw/differences.md) |
| Famicom Disk System | `crates/nesemu-core/src/fds/` | Implemented: RAM Adapter registers, drive timing (Console and Fast load), disk side switching, persistent saves, wavetable audio, and built-in [clean-room 6502 FDS BIOS](hw/fds-bios.md) |
| Regions | `crates/nesemu-core/src/region.rs` | Implemented: NTSC, PAL, and Dendy auto-detection from NES 2.0 headers and manual override |
| Input devices | `crates/nesemu-core/src/input.rs` | Implemented: 2/4 standard controllers (NES Four Score & Famicom adapter), Zapper light gun, Power Pad, Arkanoid paddle, Famicom Family Keyboard |
| Savestates | `crates/nesemu-core/src/console.rs` | Implemented: versioned `forge-state` sections (`DENDY`, `CPU `, `PPU `, `APU `, `MACH`, `CART`) with layout tests and backward-compatible loading |

## The apps

| App | Crate | State |
|---|---|---|
| Standalone app | `apps/nesemu` | Implemented on `forge-app`: Linux (x86-64/arm64, glibc/musl), macOS (universal), iOS (arm64), Windows (x86-64), Android (arm64); overlay menu, 10 savestate slots, fast forward, 7 default-built extras |
| Libretro and `forge-c` core | `apps/nesemu-libretro` | Implemented on `forge-libretro` and `forge-c`: exports both `retro_*` and `emuforge_*` with controller SVG/layout assets |
| WebAssembly core | `apps/nesemu-wasm` | Implemented on `forge-wasm`: zero-import `wasm32-unknown-unknown` core with `wasmemu` channel publishing and `.zip`/ROM loading |
| Developer CLI | `apps/nesemu-dev` | Implemented: `run`, `verify`, `core`, `reload`, `search`, `state`, `shot`, `ram`, `bootcheck`, plus `compare`/`handoff` behind `--features firmware` |
| Compatibility lab | `apps/nesemu-lab` | Implemented: headless collection sweeps and compatibility result packing |

## Commandments not kept yet

Against [emuforge's ten commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md):

| | Missing |
|---|---|
| 1. The interface | `nesemu-core` exposes its own Rust API; `apps/nesemu` and `apps/nesemu-libretro` bridge it to `forge-app`, `forge-libretro`, and `forge-c` |
| 2. One binary | Standalone binaries and `apps/nesemu-libretro` dynamic libraries are packaged separately |
| 3. Steps aside | Standalone app and separate libretro/`forge-c` libraries exist, while unified single-binary mode switching is still in forge's roadmap |
| 4. Button mapping | Controls are customizable in the menu and saved in `controls.txt`, shared across games and pads |
| 5. The base and settings | Rewind is not wired in the standalone app yet; settings are declared in `apps/nesemu/src/lib.rs` |
| 8. A standard build and speed | No automated speed benchmark gate in CI yet |
| 9. Tested in every mode | `apps/nesemu-lab` does not run TAS movie playback or live sessions directly, and CI has no game ROMs or interactive GPUs |

## Known gaps and guesses

- **Unimplemented peripherals and audio chips:** Jaleco speech hardware (games still play other
  audio channels), Datach barcode reader, Karaoke Studio microphone, Famicom keyboard data
  recorder, Famicom paddles/mats/tablets, and other rare expansion devices
  ([Controllers](hw/input.md#what-is-not-emulated)).
- **File formats and headers:** UNIF and headerless cartridge images are not supported; Mapper 185
  without a NES 2.0 submapper and ROMs with inaccurate iNES headers may require manual overrides
  ([Game files and headers](hw/files.md#when-the-header-is-wrong)).
- **FDS BIOS internal routines:** A small set of undocumented internal FDS BIOS entry points
  (`$E4A0`, `$E4F9`, `$E68F`, `$E6B0`, `$E6E3`, `$E7AD`) are not yet implemented
  ([Clean-room FDS BIOS](hw/fds-bios.md#known-differences-and-open-items)).
- **Libretro special inputs:** Light gun, Power Pad, and paddle inputs are not yet wired through
  the libretro adapter.
- **Rewind:** Not wired in the standalone app yet.
- **Unexplained hardware differences:** Remaining open questions between nesemu, Nestopia, and
  hardware are tracked in [Where it differs from its base](hw/differences.md#what-is-not-known).
