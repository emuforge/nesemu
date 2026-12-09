# Clean-room FDS BIOS

`crates/nesemu-core/src/fds/bios.rs` builds a complete 8 KiB Famicom Disk System BIOS (`$E000–$FFFF`) from scratch as native 6502 machine code generated from Rust source. It contains zero bytes from Nintendo's FDS BIOS ROM.

## Clean-room method

This replacement follows emuforge's firmware process (`guides/firmware.md` in the harness):

- **Public specification:** Entry point addresses, zero-page mirrors (`$F1–$FF`), `$0100–$0103` interrupt/reset flags, disk block structures, error codes, VRAM buffer formats, and object structures were implemented from the [NESdev Wiki *FDS BIOS*](https://www.nesdev.org/wiki/FDS_BIOS) specification.
- **Boundary watching:** Behavior that documentation leaves unspecified or ambiguous was checked with `nesemu-dev compare --firmware` and `nesemu-dev handoff --firmware` (powered by `forge-firmware`), running licensed retail FDS games against a developer's own console dump (`Nintendo Famicom Disk System BIOS (Rev 01A)`, SHA-1 `57fe1bdee955bb48d357e463ccbf129496930b62`). Only inputs, outputs, memory writes, and port writes at the BIOS entry/exit boundary were observed; the dump itself was never read, searched, or disassembled.
- **Built-in font:** Games such as *Ai Senshi Nicol*, *Relics*, and *Monitor Puzzle Kineko* read 1BPP tile data from `$E000–$E13F`. That region holds our own original 40-glyph 8×8 1BPP character set (`0–9`, `A–Z`, space, `.`, `-`, `!`) drawn directly in `bios.rs`, with zero bytes from Nintendo's font.
- **Cold boot:** Power-on skips Nintendo's title and license splash screen, sets the backdrop colour (`$3F00`) to black (`$0F`), initializes the observed handoff state, loads boot files from Disk 1 Side A, and jumps directly to `($DFFC)`.

## Observed ABI refinements

Across five refinement iterations measured with `repos/forge/tools/firmware.py` over 175 licensed retail `(Japan)` FDS releases (1,000 frames each with `--auto-flip`, authentic disk timing):

| Entry | Routine | What boundary watching showed | Games where it mattered |
|---|---|---|---|
| Cold boot | `Reset` (`$EE24` / `$FFFC`) | Handoff state `A=$10`, `X=$00`, `Y=$FF`, `SP=$FF`, `P=$20` (`CLI`), `$0100–$0103 = [C0 80 35 AC]`, `$F9–$FF = [FF 2F 00 00 00 06 10]`; 0 bytes differed in 32 KiB PRG-RAM and 8 KiB CHR-RAM after boot handoff on *Super Mario Bros. 2* and *Zelda no Densetsu* | all booting games |
| `$EAFD` | `JumpEngine` | Entry point is `$EAFD` (not `$EAFB`), writing target address to `$00/$01` | 20 games (3,141 calls, 100.0% match) |
| `$E1B2` | `VINTWait` | Preserves and restores `$0100` around the wait | 30 games (2,595 calls, 100.0% match) |
| `$E1C7` | `IRQ` | `$00–$3F` mode reads `$4031` and decrements `$0101`; `$40` mode writes `A` to `$4024`, reads `$4031` into `A` and `X`, unwinds the 3-byte IRQ stack frame, and returns via `RTS` (paired with `$E7A3` `XferByte`) | 35 games (201,732 calls, 100.0% match) |
| `$E1F8` | `LoadFiles` | Per-field Disk ID mismatch codes (`$04–$10`, notably `$07` wrong side and `$08` wrong disk) returned in both `A` and `X` with `CLI` | 66 games (only 1 remaining divergence) |
| `$E844` | `FetchDirectPtr` | Stores caller return pointer in `$05/$06`, leaving `$04` untouched | 4 games (0 gameplay divergences) |
| `$E86A` | `WriteVRAMBuffer` | Terminates `$0302` with `$FF` and resets `$0301 = 0` | 24 games (4,503 calls, 0 gameplay divergences) |
| `$E8D2`, `$E8E1` | `PrepareVRAMString` / `Strings` | `$E8E1` reads packed byte 0 `(height << 4) | width` followed immediately by tile data, keeps `$00/$01` unchanged, uses `$04 = width`, `$05 = rows`, `$06 = cols`; `$E8D2` advances `$02/$03` by `+32` and returns `Y = len - 1`, `C = 0` | 20 games (0 gameplay divergences on `$E8E1`; `$E8D2` differs only on clean font bytes in *Relics*) |
| `$E9B1`, `$E9D3` | `Random`, `CounterLogic` | `Random` uses `$00` as scratch; `CounterLogic` treats `$00+X` as a 10-frame prescaler (reloading to `$09`), decrements `X+1..=A` every call and `A+1..=Y` on reload, preserving `X` | 19 games (0 gameplay divergences) |
| `$EA1A–$EA68` | Joypad down-edge routines | `$F5/$F6` hold newly pressed (down-edge) buttons and `$F7/$F8` hold currently held buttons; loop `X = 1` down to `0` returns `X = $FF`, `Y = $F7`, `A = $F5` without touching `$00/$01` | 75 games (`$EA4C` 26 games / 10,611 calls -> 0 gameplay divergences) |
| `$EA84` | `VRAMFill` | Preserves `X` and `Y` via `$01/$02`, clears Carry, and ends with `N`/`Z` reflecting `X` (`$01`) | 70 games (304 calls, 0 gameplay divergences) |
| `$EAD2`, `$EAEA` | `MemFill`, `SetScroll` | `MemFill` fills pages `Y` down to `X` preserving `A` with `X = 0`; `SetScroll` uses `LDA $2002` (preserving `V`) | 96 games (0 gameplay divergences) |
| `$EBAF` | `LoadTileset` | Bit 1 (`$02`) selects VRAM read vs write; bits 3..2 (`$04`/`$08`/`$0C`) select 1BPP plane 0 / plane 1 / both (or `00` for 2BPP); bit 0 (`$01`) selects `$00`/`$FF` fill; keeps flags in `$04`, decrements `X` to `0`, clears `$02/$03`/`Y` | 52 games (0 CHR/PRG mismatches outside clean font) |
| `$EC22` | `UploadObject` | Column-major upload (`$04/$0C = height`, `$05 = width`) of the 12-byte object struct into shadow OAM (`$0200–$02FF`), supporting direct tile IDs (`byte 6 == 0`), tile arrangement pointers, animation frames, H/V flip, and `$80–$FF` hiding at `Y = $F4` | 7 games (7,128 calls) |

## Verification summary

In `nesemu-dev bootcheck` (480 frames, fast loading, `--auto-flip`) over all 175 licensed retail `(Japan)` FDS releases:

- **Iteration 1 (initial implementation):** 98 non-blank, 29 jammed.
- **Iteration 2:** 121 non-blank, 7 jammed.
- **Iteration 3:** 148 non-blank, 4 jammed.
- **Iteration 4–5:** **154–155 non-blank**, **0 bootable games jammed** (the only 2 jammed entries are non-bootable Disk 2 *Kouhen* releases).

## Feature isolation

Support for loading an external BIOS dump exists only behind the off-by-default `firmware` Cargo feature in `nesemu-dev` (`compare` and `handoff` subcommands) and `nesemu-core` boundary hooks. Default builds, the standalone app, `nesemu-lab`, `nesemu-libretro`, `nesemu-wasm`, and all published releases compile without the feature and always run our built-in clean-room BIOS.
