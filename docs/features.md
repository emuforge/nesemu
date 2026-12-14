# Features

nesemu implements the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base) shared by
emuforge emulators alongside NES, Famicom, Famicom Disk System, and Dendy hardware emulation.
**State** is *done*, *started*, *planned*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| Standalone app, libretro core, `forge-c` v0.2 library, and WebAssembly core | started: standalone, libretro + `forge-c` (`apps/nesemu-libretro`), and zero-import Wasm (`apps/nesemu-wasm`) are done; unified single-binary wrapping is planned |
| Game loading from command line and file picker (`.nes`, `.fds`, `.qd`, `.zip`) | done |
| Shared `forge-app` menu overlay: pause, savestates, controls, settings, reset, quit | done |
| Window, fullscreen, aspect ratio (`4:3`, `Square` with `1:1`/`8:7` dots, stretch), VSync, FPS display, screenshots | done |
| Audio output and volume control | done |
| Up to four hot-plugged gamepads and keyboard port 1 | done |
| Standard button mapping, customizable in menu | done |
| Console saves (battery-backed SRAM and FDS disk writes) | done |
| Ten savestate slots per game with thumbnails, `--state` boot, and save-backup protection | done |
| Settings persisted between runs and applied live where hardware allows | done ([Using nesemu](using.md#settings)) |
| Fast forward and rewind | started: fast forward is done; rewind is planned |
| 3D picture options, widescreen, rumble, CPU choice | not for this console: 2D fixed-resolution 8-bit hardware without native rumble or selectable CPU backends |

## The console's hardware

| Hardware | State |
|---|---|
| iNES and NES 2.0 cartridge images (`.nes`) and FDS images (`.fds`, `.qd`), plain or `.zip` | done |
| UNIF and headerless cartridge images | planned |
| Regions: NTSC, PAL, and Dendy (auto-detected or selectable) | done |
| 6502 CPU (2A03 / 2A07) and 2C02 / 2C07 PPU | done |
| 5-channel APU + VRC6, Sunsoft 5B, MMC5, Namco 163, FDS wavetable, and VRC7 FM (`forge-ym2413`) | done |
| 136 cartridge mappers ([Cartridges by mapper](hw/mappers.md)) | done |
| Famicom Disk System RAM Adapter, drive timing (Console / Fast), side switching, and clean-room 6502 FDS BIOS | done |
| Two/four controllers (NES Four Score and Famicom adapter), Zapper light gun (with crosshair), Power Pad, paddle, Famicom Family Keyboard | done |
| Configurable RAM power-on state (`All 0s`, `All 1s`, `Random`) | done |
| Jaleco speech chips, Datach barcode reader, Karaoke Studio microphone, Famicom keyboard data recorder | planned |

## Extras

[Extras](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras) are optional
crates outside `crates/nesemu-core` that plug in at the app layer. All seven extras below are
enabled by default in published builds and can be omitted with `--no-default-features`:

| Extra | Cargo feature | What it does |
|---|---|---|
| Palettes (`extras/palettes`) | `palettes` | Named palettes (Royaltea, CXA2025AS, Consumer, Canonical, Alternative, RGB, PAL, FirebrandX, Wii VC) and custom `.pal` files from `<data-dir>/palettes/` |
| Overscan (`forge-extra-overscan`) | `overscan` | Overscan border cropping presets |
| Video filter (`forge-extra-ntsc`) | `ntsc` | NTSC composite, S-Video, color bleed, RGB, and monochrome filters |
| Speed (`forge-extra-speed`) | `speed` | Scanline CPU overclock (keeping audio at 100% pitch) and no-sprite-limit toggle |
| Audio enhancements (app layer) | `audio_enhancements` | DMC pop reduction and pseudo-stereo post-processing |
| HDNes packs (`extras/hdnes`) | `hdnes` | Mesen-style `hires.txt` HD replacement packs loaded via companion files |
| Autofire (`forge-extra-autofire`) | `autofire` | Deterministic frame-counted rapid-fire |
