# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
```

The app, its menu and savestates are forge's, at the commit that the `Cargo.toml`
files name (`rev`, the same in all of them). To change forge and nesemu together, use forge by
its path while you work, and push forge first.

On Linux, the app needs the development files of ALSA and udev (`libasound2-dev`
and `libudev-dev` on Debian).

```
target/release/nesemu GAME [--fullscreen] [--volume N] [--data-dir DIR] [--frames N]
    [--screenshot-at N] [--screenshot-dir DIR] [--state STATE] [--log LEVEL]
```

Its saves, states, screenshots, `settings.txt` and `controls.txt` are in `~/.local/share/nesemu` on
Linux. With `--frames`, it says how long it took, how often it was late, and how
often there was too little sound. For unattended runs, use `--volume 0` and a
data folder of their own.

`tools/check.sh` also needs two tools:

```
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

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

## Checking savestates

```
cargo build --release --example states
unzip -p GAME.zip '*.nes' | target/release/examples/states -
```
