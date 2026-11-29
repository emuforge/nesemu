# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
```

The menu and most of the app are forge's. Until forge's commit with them is on
GitHub, `forge-menu`, `forge-app` and `forge-state` are used by their path: forge has to be beside this repository, as `./harness sync`
puts it. Before nesemu is pushed, that becomes forge's `rev`.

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

`tools/check.sh` also needs `cargo install --locked cargo-deny mdbook`.

## A release build

```
../forge/release/build-linux.sh .          # the container's build, as CI makes it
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
