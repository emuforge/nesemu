# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
tools/check.sh clippy   # only one of its parts: format, clippy, tests, licenses or markdown
```

The app, its menu and savestates are forge's, at the commit that the `Cargo.toml`
files name (`rev`, the same in all of them). To change forge and nesemu together, use forge by
its path while you work, and push forge first.

**Extras** are in `extras/` and are workspace members. The app has each through a Cargo
feature that is on by default, so every build that is published has them. To build without
them: `cargo build --release -p nesemu --no-default-features --features activity` (the app
without the palettes). `nesemu-libretro` names the features it takes. The core never depends on
an extra, and the lab has none.

On Linux, the app needs the development files of ALSA and udev (`libasound2-dev`
and `libudev-dev` on Debian). On macOS, it needs Apple's command line tools
(`xcode-select --install`), and no Xcode: it draws with Metal, whose shaders are compiled when
the window opens.

```
target/release/nesemu GAME [--fullscreen] [--volume N] [--data-dir DIR] [--frames N]
    [--screenshot-at N] [--screenshot-dir DIR] [--state STATE] [--log LEVEL]
```

`cargo build --release -p nesemu-libretro` makes the libretro core, `target/release/libnesemu_libretro.so`
on Linux and `.dylib` on macOS, and forge's `forge-libretro-check LIBRARY GAME` plays it without a window and checks
its frames, a state, and loading it again.

Its saves, states, screenshots, `settings.txt` and `controls.txt` are in `~/.local/share/nesemu` on
Linux and in `~/Library/Application Support/nesemu` on macOS. With `--frames`, it says how long it took, how often it was late, and how
often there was too little sound. For unattended runs, use `--volume 0` and a
data folder of their own.

`tools/check.sh` also needs Python 3 and two tools:

```
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

## Tools

| Tool | What it is for |
|---|---|
| `nesemu-dev` (`apps/nesemu-dev`) | runs the core without a window: times it, writes hashes of each frame, loads states in the middle, measures a search's loop, and saves pictures. `nesemu-dev` without arguments has its commands |
| [`tools/accuracycoin.py`](../tools/accuracycoin.py) | runs AccuracyCoin, and says which tests fail |
| [`tools/movies.py`](../tools/movies.py) | converts TAS movies (FM2, FM3, BK2, FCM, FMV and Chimera), and finds your game for each by its hash |
| forge's [`tools/builds.py`](https://github.com/emuforge/forge/blob/main/tools/builds.py) | compares two builds of `nesemu-dev` frame by frame, or times them. It works for any emulator that has such a program |
| `--features shadow` | compares the fast picture code with the exact one in any game |

[After a change for speed](testing.md#after-a-change-for-speed) has how they are used
together. The searches for tool-assisted runs that `nesemu-dev search` measures use
`Nes::set_headless`, `Nes::load_own` and `Nes::save_to`. **A D-pad lets go of both
opposite directions when they are held together,** and some such runs need that.

## The Android app

The app is a library (`apps/nesemu/src/lib.rs`), which forge's activity runs on Android, and which a front end with several cores links (`CORE`, without the `activity` feature). Every pre-release has the APK (`nesemu-<commit>-arm64-android.apk`), signed with emuforge's key for apps installed by hand. To build it, with the Android SDK, its NDK, the `aarch64-linux-android` target and `cargo-ndk`:

```sh
../forge/tools/android-apk.sh nesemu org.emuforge.nesemu nesemu target/android/nesemu.apk
adb install -r target/android/nesemu.apk
```

Started from its icon, it asks for a game with the system's file picker, and reads only that file. `adb shell am start -n org.emuforge.nesemu/org.emuforge.app.ForgeActivity --esa args '<game>,--log,debug'` starts it with a game in its own folder on the phone (`/sdcard/Android/data/org.emuforge.nesemu/files`, where `log.txt` is too). The icon is `packaging/android`, which `../forge/tools/android-icon.sh assets/logo/nesemu-icon.svg` makes from the logo.

## This documentation

It is the Markdown in `docs/`, and emuforge.org makes the pages. A new page goes
in `docs/SUMMARY.md`. A page starts with its one `#` heading and has no HTML, and
its links to other files are relative. `forge-docs check .` says what is wrong.
A change on `main` is on the site after its next hourly build.

## A release build

```
../forge/release/build-linux.sh .          # as CI does; forge is beside this repository
../forge/release/check-linux.sh nesemu target/release-linux/dist LABEL
```

It needs Docker (or `CONTAINER_ENGINE=podman`). It makes an AppImage, a tarball
and their checksums in `target/release-linux/dist`, for glibc 2.28 and newer. A
build from somebody's machine has `-local` in its label, which `--version` says.

On a Mac, `../forge/release/build-macos.sh .` makes `nesemu.app` in a zip, in
`target/release-macos/dist`, for macOS 12 and later: for Apple silicon, or for Apple silicon and
Intel Macs with `ARCHS="arm64 x86_64"` (Rust's `aarch64-apple-darwin` and `x86_64-apple-darwin`
targets). It is signed ad hoc and not notarized.

## Checking savestates

```
cargo build --release --example states
unzip -p GAME.zip '*.nes' | target/release/examples/states -
```
