# Releases

Versioned release notes for nesemu. Live per-game compatibility results are tracked in the
[compatibility database](https://emuforge.org/emulators/nesemu/compatibility/), never here.

## 0.1.2

Shared `forge` runtime upgrade bringing the standalone mini-frontend pause menu, cross-platform
savestate handling, Android performance hints, and `wasmemu` WebAssembly runtime integration.

- **Shared mini-frontend pause menu:** standalone builds on desktop and mobile now use `forge-app`'s
  in-game pause overlay with 16-language localization (matching OS locale automatically), DPI-aware
  landscape and portrait layouts, savestate slot cards with thumbnails, and mouse, keyboard,
  gamepad, and touch navigation.
- **Cross-platform savestates:** `forge-state` and `forge-app` now support section peek/skip and
  `EMUFORG` auto-unpack for seamless savestate sharing across standalone, `emuforge` frontend,
  `emuserver`, and `wasmemu`.
- **Android performance hints:** enables `forge-app`'s Android ADPF `APerformanceHint` frame-pacing
  hints.
- **WebAssembly and `wasmemu`:** integrates `forge`'s shared `emuforge-worker.mjs` runtime, 180 ms
  audio ring-buffer latency cap, `soundRate` reporting on every audio packet, `wasmemu-ui.wasm`
  overlay support, and automatic publishing to `wasmemu.emuforge.org`'s `stable` channel.
- **Developer CLI and docs:** `nesemu-dev --help` now exits cleanly with status 0, `tools/check.sh`
  runs the `bins` verification step, and documentation covers the full emuforge ecosystem
  (`emuforge` frontend, `emuserver`, and `wasmemu`).

## 0.1.1

The same emulation as 0.1.0, with the newer shared app and core interface from `forge`.

- **Smaller downloads:** the Linux programs, libraries and AppImages have no debug information. CI keeps
  it apart, for reading crash reports.
- **Every button has a default key,** also one that a gamepad does not have.
- **For front ends:** core interface 0.3. A page is told the exact shape of the picture, so a game in a
  browser looks as it does in the app.
- **The app** looks at gamepads less often while there is none, which uses less of the processor.

## 0.1.0 - Alpha baseline

First alpha baseline release of nesemu, a pure, safe-Rust (`#![forbid(unsafe_code)]`) Nintendo
Entertainment System, Famicom, Famicom Disk System, and Dendy emulator core and standalone app.
Famicom Disk System games boot directly with nesemu's built-in
[clean-room 6502 FDS BIOS](hw/fds-bios.md), so no FDS BIOS file is needed.

This is an alpha baseline release establishing a clean versioned starting point across desktop,
mobile, libretro, `forge-c`, and WebAssembly targets.

### Supported formats and hardware

- **Game formats:** iNES and NES 2.0 cartridge images (`.nes`), Famicom Disk System images
  (`.fds`, `.qd`), and `.zip` archives containing a supported image.
- **Console regions:** NTSC, PAL, and Dendy, selected automatically from the header or overridden
  in settings.
- **Core hardware:** Cycle-accurate 6502 CPU, dot-accurate 2C02/2C07 PPU with optimized scanline
  rendering and unchanged-line caching, 5-channel APU with expansion audio (VRC6, Sunsoft 5B,
  MMC5, Namco 163, FDS wavetable, and VRC7 FM via `forge-ym2413` with clean-room YM2413 patches),
  and [136 cartridge mappers](hw/mappers.md).
- **Famicom Disk System:** RAM Adapter registers, drive timing (Console and Fast load modes),
  disk side switching, persistent disk writes, and a built-in pure-Rust clean-room 6502 FDS BIOS
  with an original 8x8 1BPP font.
- **Input devices:** Two or four standard controllers (NES Four Score and Famicom 4-player
  adapter, auto-detected or selectable), Zapper light gun (with optional crosshair), Power Pad,
  Arkanoid paddle, and Famicom Family Keyboard.

### App, extras, and core features

- Shared `forge-app` standalone interface with gamepad/keyboard overlay menu, customizable button
  mappings, fast forward, screenshots, ten savestate slots with thumbnails and battery-save backup
  protection, and live-applied settings where hardware permits.
- Versioned `forge-state` savestates (`DENDY`, `CPU `, `PPU `, `APU `, `MACH`, `CART`) with
  backward-compatible loading across versions.
- Default-built optional extras (all removable via `--no-default-features`):
  - `extras/palettes` (`palettes`): named palettes and user `.pal` files alongside nesemu's
    computed NTSC/PAL/Dendy colour model.
  - `forge-extra-overscan` (`overscan`): overscan cropping presets.
  - `forge-extra-ntsc` (`ntsc`): NTSC composite, S-Video, color bleed, RGB, and monochrome video
    filters.
  - `forge-extra-speed` (`speed`): scanline CPU overclock (keeping audio at 100% pitch) and
    no-sprite-limit toggle.
  - `audio_enhancements`: optional DMC pop fix and pseudo-stereo post-processing.
  - `extras/hdnes` (`hdnes`): Mesen-style HDNes pack loading via companion files (`hires.txt`).
  - `forge-extra-autofire` (`autofire`): deterministic frame-counted rapid-fire.
- Dual-interface native core library (`nesemu-libretro`) exporting both libretro (`retro_*`) and
  `forge-c` (`emuforge_*`) APIs, plus zero-import WebAssembly core (`nesemu-wasm`) and developer
  tools (`nesemu-dev`, `nesemu-lab`).

### Published platforms and artifacts

All artifacts carry GitHub build provenance attestations (`gh attestation verify --signer-repo emuforge/forge`) and SHA-256
checksums (`SHA256SUMS`):

- **Linux x86-64 and arm64 (glibc 2.28+ and musl):** AppImage, `.tar.gz` standalone bundle,
  `nesemu-lab` tarball, and libretro / `forge-c` core zip.
- **macOS universal (`arm64` and `x86_64`, macOS 12+):** `nesemu.app` bundle zip and libretro /
  `forge-c` core zip.
- **iOS arm64:** Unsigned/ad-hoc `.ipa` for sideloading and `nesemu_core.framework` zip.
- **Windows x86-64:** Portable `.zip` with static MSVC CRT and libretro / `forge-c` core zip.
- **Android arm64:** Signed `.apk` and libretro / `forge-c` core zip.
- **WebAssembly (`wasm32`):** Zero-import `.wasm` core bundle with JavaScript/TypeScript loader.

### Known limitations

- Rewind is not wired in the app yet.
- UNIF and headerless cartridge files are not supported; games with incorrect iNES headers may
  require manual region or controller overrides.
- Jaleco speech chips, Datach barcode reader, Karaoke Studio microphone, Famicom keyboard data
  recorder, and some uncommon Famicom peripherals are not emulated.
- A small number of undocumented internal FDS BIOS entry points are not yet implemented (see
  [Clean-room FDS BIOS](hw/fds-bios.md)).
- Light gun, Power Pad, and paddle inputs are not yet exposed through the libretro interface.

### Documentation and attribution

- [Using nesemu](using.md) | [Status](status.md) | [Features](features.md) |
  [Architecture](architecture.md) | [Savestates](savestates.md) | [Releasing](releasing.md)
- Credits and GPL-3.0-or-later lineage: [Attribution](../ATTRIBUTION.md)
- Live per-game test results: [compatibility database](https://emuforge.org/emulators/nesemu/compatibility/)

## 0.0.1

Early pre-alpha infrastructure tag introducing the `forge-c` v0.2 ABI exports and NES controller
layout assets alongside standalone, libretro, and WebAssembly packaging.
