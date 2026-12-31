# nesemu

A Nintendo Entertainment System, Famicom, Famicom Disk System, and Dendy emulator core written in
safe Rust, part of [emuforge](https://emuforge.org). It is a port of Nestopia JG, which
[Attribution](../ATTRIBUTION.md) credits, with hardware-driven fixes, clean-room VRC7 FM audio,
and a built-in [clean-room 6502 FDS BIOS](hw/fds-bios.md).

These pages are built from the `docs/` folder of [the repository](https://github.com/emuforge/nesemu)
at `main`. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/nesemu/compatibility/), never in these pages.

## Ecosystem

nesemu runs standalone and across the broader [emuforge](https://emuforge.org) ecosystem:

- **[emuforge frontend](https://emuforge.org/frontend/):** one multi-system app for Linux, macOS,
  Windows, Android, and iOS that downloads SHA-256-verified `forge-c` cores on demand and shares
  battery/FDS saves and savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** self-hosted server for your own game library with
  in-browser play, server streaming, cross-device save sync, and pairing with the emuforge app.
- **[wasmemu](https://emuforge.org/web/):** embeddable WebAssembly player (`<emuforge-player>`,
  `wasmemu-pack`) serving nesemu's `stable` and `nightly` browser cores at `wasmemu.emuforge.org`.

## Using and building

- **[Using nesemu](using.md)**: running games, controls, menu settings, extras, savestates, and libretro usage.
- **[Status](status.md)**: implemented console subsystems, apps, commandments remaining, and known gaps.
- **[Features](features.md)**: emuforge base features, NES/Famicom/FDS hardware coverage, and optional extras.
- **[Development](development.md)**: building, `tools/check.sh`, `nesemu-dev`, libretro, WebAssembly, and local release builds.
- **[Testing](testing.md)**: AccuracyCoin, movie playback, optimization verification, and what each test can show.
- **[Releasing](releasing.md)**: CI workflows, published platform artifacts, and provenance attestation.
- **[Releases](releases.md)**: versioned release notes and alpha baseline highlights.

## Design

- **[Architecture](architecture.md)**: crates, timing model, scheduling, and how cartridge boards fit in.
- **[Performance](performance.md)**: catch-up scheduling, scanline batching, wait-loop skipping, and equivalence verification.
- **[Savestates](savestates.md)**: versioned `forge-state` sections, layout checks, and compatibility rules.
- **[How it was made](how-it-was-made.md)**: owner decisions, agent work, build order, and verification caveats.
- **[Adding a board](adding-a-board.md)**: porting and testing a cartridge mapper from documentation.

## Hardware and formats

- **[The hardware](hw/README.md)**: system map linking CPU, PPU, APU, regions, file formats,
  Famicom Disk System hardware, clean-room FDS BIOS, input devices, all 136 mappers, and
  differences from the base.

nesemu is licensed under the GNU General Public License, version 3 or later. Full credits are in
[Attribution](../ATTRIBUTION.md). No game or console ROM data is included.
