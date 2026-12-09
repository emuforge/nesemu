# Famicom Disk System

The Famicom Disk System (FDS) attaches through the Ricoh 2C33 RAM Adapter (`crates/nesemu-core/src/fds/`). Its hardware registers, disk drive state machine and wavetable audio are ported from Nestopia's `NstFds.cpp` (`ATTRIBUTION.md`) and cross-checked against the [NESdev Wiki](https://www.nesdev.org/wiki/FDS).

## Memory and registers

| Address | What is there |
|---|---|
| `$4020–$4026` | 16-bit IRQ timer latch and control, I/O enable (`$4023`), disk write data (`$4024`), drive control and mirroring (`$4025`), external connector (`$4026`) |
| `$4030–$4033` | Disk and timer status (`$4030`), disk read data (`$4031`), drive status (`$4032`), battery and external input (`$4033`) |
| `$4040–$4092` | Wavetable expansion audio (64-step 6-bit wavetable, frequency modulator, volume and modulation envelopes, master volume and low-pass filter) |
| `$6000–$DFFF` | 32 KiB PRG-RAM |
| `$E000–$FFFF` | 8 KiB [clean-room FDS BIOS](fds-bios.md) |
| PPU `$0000–$1FFF` | 8 KiB CHR-RAM |

Nametable mirroring switches dynamically on `$4025` bit 3 (0 = vertical, 1 = horizontal).

## Disk images and sides

nesemu opens headered `.fds` (`FDS\x1a`, 16-byte header + `N × 65,500` bytes), headerless `.fds` (`N × 65,500` bytes), and `.qd` (`N × 65,536` bytes), directly or inside a `.zip`.

When loaded, each logical side is converted into an 80,000-byte physical stream with lead-in and inter-block gaps, `$80` block-start markers, and Ricoh 2C33 CRC-16 (`0x8408` polynomial) trailers so both our BIOS and games that read the drive registers directly see physical disk blocks.

- **Fast disk loading** is on by default: gap bytes are skipped once transfer is enabled and byte transfers run at 24 CPU cycles per byte (holding whenever the previous byte's transfer flag has not been consumed yet, so neither polling nor IRQ loops overrun).
- **Disk sides** are switched from the menu (`Disk side`: `Disk 1 Side A`, `Disk 1 Side B`, `Disk 2 Side A`, `Disk 2 Side B`, or `Ejected`). Flipping ejects the disk briefly so games observing `$4032` bit 0 see the swap cleanly.
- **Disk saves** are extracted back to logical `.fds` sides (`N × 65,500` bytes) whenever a game writes to disk and stored through the standard battery save path.
- **Savestates** store a sparse diff against the original physical disk streams rather than duplicating full 80,000-byte sides.

## Expansion audio

`fds/audio.rs` emulates the 2C33's 64-sample 6-bit wavetable channel, 32-entry 3-bit frequency modulation unit, dual envelope generators, master volume divider (`$4089`), and single-pole low-pass filter, mixed at 48 kHz through `sound::Player`.
