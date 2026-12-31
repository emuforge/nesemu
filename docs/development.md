# Development

Building, testing, running developer tools, and producing local release packages for nesemu.

## Prerequisites and checks

Install the Rust toolchain pinned by `rust-toolchain.toml` (MSRV 1.90, Rust 2024 edition), plus
Python 3 and:

```sh
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

On Linux, the standalone app needs ALSA and udev development headers (`libasound2-dev` and
`libudev-dev` on Debian/Ubuntu). On macOS, Xcode Command Line Tools (`xcode-select --install`)
are sufficient; the window renders with Metal.

```sh
cargo build --release
cargo test --workspace
tools/check.sh          # full CI suite (run before every push)
tools/check.sh clippy   # single check: format, clippy, tests, bins, licenses, or markdown
```

## Workspace layout and extras

The shared app shell, savestates, libretro/`forge-c`/Wasm adapters, and shared extras come from
`emuforge/forge` at the commit pinned in the workspace manifests.

Optional extras live in `extras/` (`extras/palettes`, `extras/hdnes`) or in `forge`
(`forge-extra-overscan`, `forge-extra-ntsc`, `forge-extra-speed`, `forge-extra-autofire`). All
seven extras (`palettes`, `overscan`, `ntsc`, `speed`, `audio_enhancements`, `hdnes`, `autofire`)
are enabled by default in `apps/nesemu` and built into every release. To build the core app
without extras:

```sh
cargo build --release -p nesemu --no-default-features --features activity
```

`crates/nesemu-core` never depends on any extra, and `apps/nesemu-lab` runs the pure core.

## Running the standalone app, libretro, and WebAssembly

```sh
target/release/nesemu GAME [--fullscreen] [--volume N] [--data-dir DIR] [--frames N]
    [--screenshot-at N] [--screenshot-dir DIR] [--state STATE] [--log LEVEL]
```

With `--frames`, the app prints total duration, late-frame count, and audio underrun count. For
unattended runs, pass `--volume 0` and an isolated `--data-dir`.

- **Libretro and `forge-c` library:**
  ```sh
  cargo build --release -p nesemu-libretro
  forge-libretro-check target/release/libnesemu_libretro.so GAME
  ```
  (On macOS, `libnesemu_libretro.dylib`; on Windows, `nesemu_libretro.dll`.)
- **WebAssembly core:**
  ```sh
  rustup target add wasm32-unknown-unknown
  ../forge/release/build-wasm.sh .
  ```
- **Android APK:** requires Android SDK/NDK, `aarch64-linux-android`, and `cargo-ndk`:
  ```sh
  ../forge/tools/android-apk.sh nesemu org.emuforge.nesemu nesemu target/android/nesemu.apk
  adb install -r target/android/nesemu.apk
  ```
  Launch with arguments over ADB via
  `adb shell am start -n org.emuforge.nesemu/org.emuforge.app.ForgeActivity --esa args '<game>,--log,debug'`.

## Developer tools

| Tool | Purpose |
|---|---|
| `nesemu-dev` (`apps/nesemu-dev`) | Headless runner: `run` (frame timing + RAM hash), `verify` (per-frame memory/picture/sound/state hashes), `core` (headless equivalence check), `reload` (mid-run savestate verification), `search` (TAS search benchmark), `state`, `shot`, `ram`, `bootcheck` (FDS boot test), and `compare`/`handoff` (FDS BIOS boundary watching behind `--features firmware`) |
| `nesemu-lab` (`apps/nesemu-lab`) | Automated headless compatibility sweep runner and packager |
| [`tools/accuracycoin.py`](../tools/accuracycoin.py) | Runs AccuracyCoin and reports failing subtests |
| [`tools/movies.py`](../tools/movies.py) | Converts TAS movies (`FM2`, `FM3`, `BK2`, `FCM`, `FMV`, Chimera) and matches them to ROMs by hash |
| forge's [`tools/builds.py`](https://github.com/emuforge/forge/blob/main/tools/builds.py) | Compares two builds of `nesemu-dev` frame by frame or benchmarks them |
| `--features shadow` | Runs dot-accurate reference PPU in lockstep against the fast PPU on any game |

See [Testing](testing.md#after-a-change-for-speed) for combining these tools during optimization
work.

## Checking savestates

```sh
cargo build --release --example states
unzip -p GAME.zip '*.nes' | target/release/examples/states -
```

## Documentation and local release builds

Documentation lives in `docs/` as plain Markdown (no HTML, no em dashes, relative links within
`docs/`). Validate with `forge-docs check .`. Build Rustdoc locally with
`cargo doc --workspace --no-deps`.

For container and native release builds matching CI (Linux glibc/musl, macOS universal, iOS,
Windows, Android, and WebAssembly), see [Releasing](releasing.md#local-release-builds).
