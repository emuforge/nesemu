# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
```

`tools/check.sh` also needs `cargo install --locked cargo-deny mdbook`.
