# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
```

The menu and most of the app are forge's. Until forge's commit with them is on
GitHub, `forge-menu` and `forge-app` are used by their path: forge has to be beside this repository, as `./harness sync`
puts it. Before nesemu is pushed, that becomes forge's `rev`.

On Linux, the app needs the development files of ALSA and udev (`libasound2-dev`
and `libudev-dev` on Debian).

```
target/release/nesemu GAME [--fullscreen] [--volume N] [--data-dir DIR] [--frames N]
    [--screenshot-at N] [--screenshot-dir DIR]
```

Its saves, screenshots and `controls.txt` are in `~/.local/share/nesemu` on
Linux. With `--frames`, it says how long it took, how often it was late, and how
often there was too little sound. For unattended runs, use `--volume 0` and a
data folder of their own.

`tools/check.sh` also needs `cargo install --locked cargo-deny mdbook`.
