# Clean-room FDS BIOS

The Famicom Disk System maps an 8 KiB BIOS ROM at `$E000–$FFFF`. Unlike a simple boot ROM that
only runs once at power-on, FDS games stay linked to it throughout gameplay: hardware NMI and IRQ
vectors live inside it, and games call dozens of BIOS entry points for disk loading and saving,
VRAM transfers, joypad reading, OAM metasprite uploads, and tile decompression. Some games also
read the BIOS's built-in 1BPP font from `$E000–$E13F`.

**nesemu never needs Nintendo's FDS BIOS.** `crates/nesemu-core/src/fds/bios.rs` builds a complete
8 KiB replacement at runtime from pure Rust source as native 6502 machine code. It contains zero
bytes from Nintendo's ROM and skips Nintendo's title and license splash screen, booting straight
into Disk 1 Side A over a black backdrop.

## How it was made

This replacement was built under emuforge's clean-room firmware process
([`guides/firmware.md`](https://github.com/emuforge/harness/blob/main/guides/firmware.md)):

1. **Public ABI implementation first.** We wrote a minimal 6502 assembler with label patching in
   Rust (`Asm` in `bios.rs`, requiring no external assembler at build time). Fixed public entry
   points in `$E149–$EE24` dispatch to our own 6502 routines in `$F000–$FFF9`, with hardware
   vectors at `$FFFA–$FFFF`. Every entry point, zero-page mirror (`$F1–$FF`), `$0100–$0103`
   interrupt/reset flag, disk block structure, error code, VRAM buffer format, and object struct
   started from the public [NESdev Wiki *FDS BIOS*](https://www.nesdev.org/wiki/FDS_BIOS)
   specification.
2. **Original 8×8 1BPP font.** Games such as *Ai Senshi Nicol*, *Relics*, and *Monitor Puzzle
   Kineko* copy 1BPP character tiles directly from `$E000–$E13F`. Rather than leaving ROM code
   there or copying any font, we moved all helper routines into `$F000+` and drew our own original
   40-glyph 8×8 1BPP character set (`0–9`, `A–Z`, space, `.`, `-`, `!`) in `write_clean_font()`.
3. **Boundary watching against a developer's own dump.** Using the off-by-default `firmware`
   Cargo feature in `nesemu-dev` (`compare` and `handoff` subcommands, backed by `forge-firmware`),
   we ran licensed retail FDS games against a developer's own console dump
   (`Nintendo Famicom Disk System BIOS (Rev 01A)`, SHA-1
   `57fe1bdee955bb48d357e463ccbf129496930b62`):
   - `nesemu-dev handoff GAME.fds --firmware BIOS.bin --frames 900` runs from power-on until the
     BIOS first enters game RAM (`$0000–$DFFF`) and reports only the handoff CPU registers,
     zero-page/stack state, and any byte differences in 32 KiB PRG-RAM and 8 KiB CHR-RAM.
   - `nesemu-dev compare GAME.fds --firmware BIOS.bin --frames 1000 --auto-flip` intercepts every
     call from game code into `$E000–$FFFF`, runs the same pre-call machine state through both the
     original dump and our clean BIOS, compares only boundary outputs (registers, RAM/PRG-RAM/
     CHR-RAM writes, I/O port writes, and cycle counts), and follows up to 30 frames of gameplay
     to distinguish harmless internal differences from differences that change what a game does.
   - `repos/forge/tools/firmware.py run` and `rank` swept 175 licensed retail `(Japan)` FDS
     releases across five iterations, ranking every entry point by how many games diverged in play.

### What it rests on

- **[NESdev Wiki *FDS BIOS*](https://www.nesdev.org/wiki/FDS_BIOS)** and
  **[FDS disk format / registers](https://www.nesdev.org/wiki/FDS):** public documentation of
  entry addresses, calling conventions, error codes, VRAM buffer layouts, and object structures.
- **Boundary observations (`forge-firmware`)** from a developer's own FDS BIOS Rev 01A dump across
  175 licensed retail `(Japan)` FDS releases.

### What it does not use

- Zero bytes from Nintendo's FDS BIOS ROM (code, tables, splash screen, or font).
- No disassembly, trace, or instruction log of Nintendo's FDS BIOS (neither locally nor from
  published disassemblies).
- No code from any other emulator's or community project's FDS BIOS replacement.
- No developer `--firmware` logs, reports, or savestates are committed or published.

## Observed ABI refinements

Every refinement below came from boundary observations across the 175-game retail sweep (1,000
frames each with `--auto-flip`, authentic disk timing):

| Entry | Routine | What boundary watching showed | Result after our change |
|---|---|---|---|
| Cold boot | `Reset` (`$EE24` / `$FFFC`) | Handoff state `A=$10`, `X=$00`, `Y=$FF`, `SP=$FF`, `P=$20` (`CLI`), `$0100–$0103 = [C0 80 35 AC]`, `$F9–$FF = [FF 2F 00 00 00 06 10]`; 0 bytes differed in 32 KiB PRG-RAM and 8 KiB CHR-RAM after boot handoff on *Super Mario Bros. 2* and *Zelda no Densetsu* | 4 games calling `$EE24` directly: 0 gameplay divergences |
| `$EAFD` | `JumpEngine` | Entry point is `$EAFD` (not `$EAFB`), writing target address to `$00/$01` | 20 games (3,141 calls): 100.0% match |
| `$E1B2` | `VINTWait` | Saves and restores `$0100` around the wait | 30 games (2,595 calls): 100.0% match |
| `$E1C7` | `IRQ` | `$00–$3F` skip-bytes mode reads `$4031` and decrements `$0101`; `$40` transfer mode writes `A` to `$4024`, reads `$4031` into `A` and `X`, unwinds the 3-byte IRQ stack frame without clobbering `A`/`X`, and returns via `RTS` (paired with `$E7A3` `XferByte`) | 35 games (201,732 calls): 100.0% match (down from 193,424 differing calls) |
| `$E1F8` | `LoadFiles` | Per-field Disk ID mismatch codes (`$04–$10`, notably `$07` wrong side and `$08` wrong disk) returned in both `A` and `X` with `CLI` | 66 games: 1 remaining divergence (*Professional Mahjong Gokuu*) |
| `$E844` | `FetchDirectPtr` | Stores caller return pointer in `$05/$06`, leaving `$04` untouched | 4 games: 0 gameplay divergences |
| `$E86A` | `WriteVRAMBuffer` | Terminates `$0302` with `$FF` (not `$00`) and resets `$0301 = 0` | 24 games (4,503 calls): 0 gameplay divergences |
| `$E8D2`, `$E8E1` | `PrepareVRAMString` / `Strings` | `$E8E1` reads packed byte 0 `(height << 4) | width` followed immediately by tile bytes, keeps `$00/$01` unchanged, uses `$04 = width`, `$05 = rows`, `$06 = cols`; `$E8D2` preserves stack alignment before fetching the inline pointer, advances `$02/$03` by `+32`, and returns `Y = len - 1`, `C = 0` | 20 games: `$E8E1` 0 gameplay divergences (down from 9); `$E8D2` differs only on clean font bytes in *Relics* |
| `$E9B1`, `$E9D3` | `Random`, `CounterLogic` | `Random` uses `$00` as scratch; `CounterLogic` treats `$00+X` as a 10-frame prescaler (reloading to `$09`), decrements `X+1..=A` every call and `A+1..=Y` on reload, preserving `X` | 19 games: 0 gameplay divergences |
| `$EA1A–$EA68` | Joypad down-edge routines | `$F5/$F6` hold newly pressed (down-edge) buttons and `$F7/$F8` hold currently held buttons; looping `X = 1` down to `0` leaves `X = $FF`, `Y = $F7`, `A = $F5` without touching `$00/$01` | `$EA4C` (26 games, 10,611 calls): 0 gameplay divergences (down from 6) |
| `$EA84` | `VRAMFill` | Preserves `X` and `Y` via `$01/$02`, clears Carry, and ends with `N`/`Z` reflecting `X` (`$01`) | 70 games (304 calls): 0 gameplay divergences (down from 13) |
| `$EAD2`, `$EAEA` | `MemFill`, `SetScroll` | `MemFill` fills pages `Y` down to `X` preserving `A` with `X = 0`; `SetScroll` uses `LDA $2002` (preserving `V`) | 96 games: 0 gameplay divergences |
| `$EBAF` | `LoadTileset` | Bit 1 (`$02`) selects VRAM read vs write; bits 3..2 (`$04`/`$08`/`$0C`) select 1BPP plane 0 / plane 1 / both (or `00` for 2BPP); bit 0 (`$01`) selects `$00`/`$FF` fill; keeps flags in `$04`, decrements `X` to `0`, clears `$02/$03`/`Y` | 52 games: 0 CHR-RAM/PRG-RAM mismatches outside clean font |
| `$EC22` | `UploadObject` | Column-major upload (`$04/$0C = height`, `$05 = width`) of the 12-byte object struct into shadow OAM (`$0200–$02FF`), supporting direct tile IDs (`byte 6 == 0`), tile arrangement pointers, animation frames, H/V flip, and `$80–$FF` hiding at `Y = $F4` | 7 games (7,128 calls) |

## Known differences and open items

- **Boot splash skipped:** Cold boot skips Nintendo's title/license screen and sets `$3F00` to black
  (`$0F`) before loading Disk 1 Side A directly.
- **Original font at `$E000–$E13F`:** Games copying glyphs from the BIOS font (*Ai Senshi Nicol*,
  *Relics*, *Monitor Puzzle Kineko*) render our original clean-room glyphs rather than Nintendo's.
- **Unimplemented internal disk helpers:** A few games call undocumented internal disk routines
  directly (`$E4A0`, `$E4F9`, `$E68F`, `$E6B0`, `$E6E3`, `$E7AD`), notably *Yume Koujou - Doki Doki
  Panic* (during mid-game disk access) and the developer diagnostic card *FMC Disk Card Checker*.
  High-level disk calls (`$E1F8`, `$E237`, `$E239`, `$E2B7`, `$E2BB`, `$E301`, `$E305`, `$E32A`)
  and `$E3E7`/`$E445`/`$E484`/`$E778`/`$E7A3` are implemented.

## Verification

In `nesemu-dev bootcheck` (480 frames, fast disk reads, `--auto-flip`) across 175 licensed retail
`(Japan)` FDS releases:

- **Iteration 1 (initial implementation):** 98 non-blank, 29 jammed.
- **Iteration 2:** 121 non-blank, 7 jammed.
- **Iteration 3:** 148 non-blank, 4 jammed.
- **Iteration 4–5:** **154–155 non-blank**, **0 bootable games jammed** (the only 2 jammed entries
  are non-bootable Disk 2 *Kouhen* releases).

Core unit tests in `crates/nesemu-core/src/fds/mod.rs` also verify cold boot, `JumpEngine`,
`MemFill`, `Random`, `CounterLogic`, `PrepareVRAMString`, `UploadObject`, `WriteFile` disk-save
round-trip through `battery()` / `load_battery()`, and savestate round-trip.

## Feature isolation

Loading an external BIOS dump exists only behind the off-by-default `firmware` Cargo feature in
`nesemu-dev` (`compare` and `handoff`) and `nesemu-core` boundary hooks. Default builds, the
standalone app, `nesemu-lab`, `nesemu-libretro`, `nesemu-wasm`, and all published releases compile
without the feature and always run our built-in clean-room BIOS.
