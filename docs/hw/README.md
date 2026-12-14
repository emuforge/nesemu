# The hardware

Reference pages describing each major part of the Nintendo Entertainment System, Famicom,
Famicom Disk System, and Dendy as implemented in `crates/nesemu-core`.

- **[The processor](cpu.md):** 2A03/2A07 6502 core, memory map, bus cycles, interrupts, and DMA.
- **[The picture](ppu.md):** 2C02/2C07 PPU registers, scanline timing, sprite evaluation, and measured colour decoding.
- **[Sound](apu.md):** 5-channel APU, frame counter, DMC, mixing, and cartridge/FDS expansion audio (including VRC7 via `forge-ym2413`).
- **[NTSC, PAL and Dendy](regions.md):** master clocks, CPU/PPU dividers, frame lengths, and region detection.
- **[Game files and headers](files.md):** iNES, NES 2.0, `.fds`/`.qd` images, header handling, and known header issues.
- **[Famicom Disk System](fds.md):** RAM Adapter memory map, disk drive registers, timing, saves, and wavetable audio.
- **[Clean-room FDS BIOS](fds-bios.md):** pure-Rust 6502 BIOS replacement, original 1BPP font, boundary-watched ABI refinements, and remaining internal entry points.
- **[Controllers and other devices](input.md):** standard pads, four-player adapters, Zapper light gun, Power Pad, paddle, Family Keyboard, and unemulated peripherals.
- **[Cartridges by mapper](mappers.md):** all 136 implemented mappers, board notes, and known gaps.
- **[Where it differs from its base](differences.md):** documented hardware-driven divergences from Nestopia JG with sources.
