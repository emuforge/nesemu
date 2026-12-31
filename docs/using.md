# Using nesemu

How to start games, configure controls and settings, use palettes and HD packs, manage saves and
savestates, and run nesemu in libretro or multi-system front ends.

## Starting a game

Builds for Linux (x86-64 and arm64, glibc and musl), macOS (universal, macOS 12+), iOS (arm64),
Windows (x86-64), Android (arm64), and WebAssembly are published on the
[releases page](https://github.com/emuforge/nesemu/releases). On Linux, make an AppImage
executable first:

```sh
chmod +x nesemu-*.AppImage
./nesemu-*.AppImage game.zip
```

Starting the app with no arguments (or opening it from a desktop menu, Finder/Dock, or mobile app
icon) opens the system file picker.

A game is a `.nes` (iNES or NES 2.0), `.fds`, or `.qd` file, or a `.zip` containing one. Game
files are read-only. For cartridges, the [header](hw/files.md) declares the mapper, region, and
controllers; **an incorrect header can cause graphical glitches, wrong speed, or failure to boot.**
FDS disk images boot directly with nesemu's built-in [clean-room FDS BIOS](hw/fds-bios.md).

Common command-line options:

| Option | Effect |
|---|---|
| `--data-dir DIR` | Override the data folder (saves, savestates, screenshots, settings, palettes) |
| `--fullscreen` | Start in fullscreen and save the setting |
| `--volume N` | Set output volume (`0` to `100`) |
| `--state N\|FILE` | Boot directly from savestate slot `0`..`9` or a `.state` file |
| `--log LEVEL` | Log verbosity (`off`, `error`, `warn`, `info`, `debug`, `trace`) |
| `--frames N` | Exit after `N` frames (useful for automated checks) |
| `--screenshot-at N` | Capture a screenshot at frame `N` |
| `--screenshot-dir DIR` | Override screenshot output directory |
| `--install-desktop` | Install the Linux desktop entry and icon |
| `--install-libretro DIR` | Copy `libnesemu_libretro` and `.info` into a libretro cores folder |
| `--version`, `--help` | Print build version/commit or command-line help |

## Controls

### Emulator hotkeys

| Key / Input | Action |
|---|---|
| `F1`, `Escape`, or gamepad Guide button | Open or close the menu (pauses the game) |
| `F2` / `F4` | Save / load state in the current slot |
| `F6` / `F7` | Previous / next savestate slot (`0` to `9`) |
| `Tab` (held) | Fast forward |
| `F11`, `Alt+Enter`, or double-click | Toggle fullscreen (double-click disabled when mouse is light gun or paddle) |
| `F12` | Save a screenshot |

### Standard controllers and peripherals

Up to four gamepads are supported and hot-plugged in port order; the keyboard plays port 1. Every
binding can be customized in the menu's **Controls** page and saved to `controls.txt` (delete
`controls.txt` to restore defaults).

| Gamepad (by position) | Keyboard | NES / Famicom controller |
|---|---|---|
| D-pad or left stick | Arrow keys or `W A S D` | D-pad |
| East / South | `X` / `Z` | A / B |
| Start / Select | `Enter` / `Backspace` | Start / Select |

When **Plugged in** is `Auto`, a game whose header (or four-player table) requests a special
device gets it automatically; otherwise choose it manually in the menu:

| Device | How to use it |
|---|---|
| Light gun (Zapper) | Aim with the mouse; left button pulls the trigger, right button shoots away from the screen |
| Paddle (Arkanoid) | Move the mouse; left button is the paddle button |
| Power Pad | `7 8 9 0`, `U I O P`, and `J K L ;` map to the three rows of four |
| Famicom Keyboard | Standard typing keys; `Numpad 1`..`8` = F1..F8, `Numpad 0` = ESC, `End` = STOP, `Page Down` = KANA, `Left Alt` = GRPH, `Home` = CLR HOME, `'` = `:`, backtick = `@`, `=` = `^`, `\` = yen, `Numpad .` = `_` |

## Settings

Press `F1`, `Escape`, or the gamepad Guide button in standalone mode to open the shared
`forge-app` mini-frontend pause menu. It supports gamepad, keyboard, mouse, and touch navigation
across 16 languages (matching the OS locale automatically), with DPI-aware landscape and portrait
layouts, ten savestate slot cards with thumbnails, and categorized display, audio, core, controls,
and touch settings.

The menu contains shared `forge-app` settings (Fullscreen, Aspect, VSync, Show FPS, Volume) plus
the NES settings below (defined in `apps/nesemu/src/lib.rs` and saved in `settings.txt`):

| Setting | Values (default first) | Applies |
|---|---|---|
| Region | `Auto`, `NTSC`, `PAL`, `Dendy` | On reset |
| Plugged in | `Auto`, `Two`, `Four`, `Light gun`, `Power Pad`, `Paddle`, `Four (Famicom)`, `Keyboard` | Immediately |
| Square dots | `1:1`, `8:7` (used when Aspect is `Square`) | Immediately |
| Palette (`palettes` extra) | nesemu's own colours, named palettes, or user `.pal` files ([below](#palettes)) | Immediately |
| Overscan (`overscan` extra) | `None`, standard overscan crop presets | Immediately |
| Video filter (`ntsc` extra) | `Off`, composite / S-Video / color bleed / RGB / monochrome modes | Immediately |
| Zapper crosshair | `Off` / `On` | Immediately |
| Audio enhancement (`audio_enhancements` extra) | `Off`, `DMC Pop Fix`, `Pseudo-Stereo`, `DMC Fix + Stereo` | Immediately |
| CPU overclock (`speed` extra) | `Off`, scanline overclock presets (keeps audio at 100% pitch) | Immediately |
| No sprite limit (`speed` extra) | `Off` / `On` | Immediately |
| Turbo rate (`autofire` extra) | `Off`, deterministic rapid-fire rates | Immediately |
| HD packs (`hdnes` extra) | `Off` / `On` (loads companion `hires.txt` Mesen-style HDNes packs) | Immediately |
| Disk side | `Auto`, `Disk 1 Side A`, `Disk 1 Side B`, `Disk 2 Side A`, `Disk 2 Side B`, `Ejected` | Immediately |
| FDS fast load | `Console`, `Fast` | Immediately |
| RAM power-on | `All 0s`, `All 1s`, `Random` | On reset |

VSync defaults to off because NES frame rates differ slightly from 60 Hz desktop displays.
**Reset game** in the menu power-cycles the console.

## Palettes

- **Measured default colours:** nesemu's default palette computes each colour from published NTSC
  voltage/phase measurements and SMPTE 170M decoding ([The picture](hw/ppu.md#colours)).
- **Named and custom `.pal` palettes (`extras/palettes`):** Included in all published builds.
  Provides Royaltea, CXA2025AS (US/JP), Consumer, Canonical, Alternative, RGB, PAL, seven
  FirebrandX palettes, two Wii Virtual Console palettes, and user `.pal` files (64 colours /
  192 bytes or 512 colours / 1,536 bytes) placed in `<data-dir>/palettes/`.

## HD packs

**HDNes packs (`extras/hdnes`):** Included in all published builds. When **HD packs** is enabled
and a `hires.txt` pack sits beside the ROM (or inside a ZIP companion bundle), nesemu applies the
pack's tile upscaling, overscan, and replacement sheets. When disabled or absent, it is a
zero-cost no-op.

## Saves, savestates, and data directory

Default data directory: `~/.local/share/nesemu` on Linux,
`~/Library/Application Support/nesemu` on macOS, `%APPDATA%\nesemu` on Windows, and app-private
storage on Android/iOS. Use `--data-dir` to override.

- **Battery and FDS disk saves:** Written as you play and on exit.
- **Savestates:** Ten slots per game (`slot0`..`slot9`) with thumbnails. A savestate also stores
  battery/disk save data; if loading a state differs from the current save file, nesemu backs up
  the existing save to `<id>.before-state-<n>.sav` (keeping the last ten backups). Incompatible or
  corrupt states are rejected cleanly ([Savestates](savestates.md)).

## Platform notes and the emuforge ecosystem

- **Linux (x86-64 and arm64, glibc 2.28+ and musl):** AppImage and `.tar.gz` bundles; Wayland and
  X11 supported via `forge-app`.
- **macOS (universal arm64 + x86-64, macOS 12+):** Unzip `nesemu.app`. Signed ad hoc and not
  notarized; allow once in System Settings > Privacy & Security. Game Mode is declared so the
  gamepad Home button opens nesemu's menu.
- **iOS (arm64):** Sideload the unsigned/ad-hoc `.ipa` or embed `nesemu_core.framework`.
- **Windows (x86-64):** Portable `.zip` with static MSVC CRT (no redistributables needed).
- **Android (arm64):** Install the signed `.apk`; games are opened via the system document picker.
- **WebAssembly (`nesemu-wasm`) and [wasmemu](https://emuforge.org/web/):** Zero-import
  `nesemu.wasm` module paired with `forge`'s shared `emuforge-worker.mjs` runtime and
  `wasmemu-ui.wasm` in-game overlay, with native `.zip`/ROM loading. Published automatically to
  the `stable` and `nightly` channels at `wasmemu.emuforge.org` for embedding with
  `<emuforge-player>` or bundling with `wasmemu-pack`.
- **[emuforge frontend](https://emuforge.org/frontend/):** Multi-system desktop and mobile app
  that downloads nesemu's SHA-256-verified `forge-c` core on demand and shares battery/FDS saves
  and savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** Self-hosted library server that plays your games
  in any browser via WebAssembly or streams them from the server, pairs with the emuforge app for
  native playback, and syncs saves and savestates across devices.
- **Libretro and `forge-c` (`nesemu-libretro`):** Install into RetroArch or another libretro
  front end with `nesemu --install-libretro ~/.config/retroarch/cores`. All core and extra
  settings appear as core options. Standard RetroPad mapping binds South = B and East = A. Light
  gun, Power Pad, and paddle inputs are not exposed through libretro yet. Custom `.pal` files are
  read from `nesemu/palettes` inside the front end's save or system directory. The same dynamic
  library (`nesemu_libretro`) also exports the `emuforge_*` C API with embedded NES controller
  SVG/layout metadata for multi-system front ends.

## Troubleshooting

| Symptom | Likely cause |
|---|---|
| Game refuses to start and names a mapper | That mapper is not implemented yet ([Cartridges by mapper](hw/mappers.md)) |
| Scrolling or mirroring glitches | Header mirroring bit is wrong ([Game files and headers](hw/files.md)) |
| Plays ~20% too fast with high-pitched audio | PAL ROM with an old iNES header: set **Region** to `PAL` and reset |
| Controls do not respond | Game expects a specific peripheral in **Plugged in** or an unemulated device |
| *Kyuukyoku Harikiri Koushien* stops at a message | It has just initialized its save RAM: quit and restart |

To report a bug, see the
[report playbook](https://github.com/emuforge/harness/blob/main/guides/playbooks/report.md).
Include `nesemu --version` and the game name, and never attach game files.
