<p align="center">
  <img src="assets/logo/nesemu-text.svg" alt="nesemu" width="420">
</p>

A Nintendo Entertainment System, Famicom and Famicom Disk System emulator core in Rust, part of
[emuforge](https://emuforge.org).

`docs/status.md` says what works. Disk games run with our built-in clean-room 6502 FDS BIOS; no
external BIOS file is needed.

```
cargo build --release
target/release/nesemu game.zip       # or game.nes / game.fds / game.qd; --help has the keys
```

- **Documentation:** <https://emuforge.org/emulators/nesemu/docs/>
- **Builds:** each commit to `main` is a pre-release on the
  [releases page](https://github.com/emuforge/nesemu/releases), for Linux (x86-64 and arm64,
  glibc and musl), macOS (universal: Apple silicon and Intel), iOS (arm64), Windows (x86-64),
  Android (arm64), and WebAssembly. On Linux, a download is not executable yet:
  `chmod +x nesemu-*.AppImage`. Running with no arguments opens a file picker to choose a game.
- **What games do on it:** <https://emuforge.org/emulators/nesemu/compatibility/>
- **All-in-one app:** [emuforge](https://emuforge.org/frontend/) runs nesemu and every other emuforge core on Linux, macOS, Windows, Android, and iOS.
- **Self-hosted library:** [emuserver](https://emuforge.org/server/) serves your games in any browser, streams from your server, and syncs saves with the emuforge app.
- **In the browser:** [wasmemu](https://emuforge.org/web/) embeds the nesemu WebAssembly core on websites and web apps via hosted `stable` and `nightly` channels.
- **To help,** with an agent or without, start from the
  [harness](https://github.com/emuforge/harness).

nesemu builds on the work of others, which `ATTRIBUTION.md` credits. You need your
own games. None are here, and please do not ask for any.

GPL-3.0-or-later (`COPYING`).
