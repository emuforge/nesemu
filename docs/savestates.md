# Savestates

A nesemu savestate captures every mutable piece of console state. It omits read-only cartridge
PRG/CHR ROM, controller configuration, and host presentation settings.

## Format and sections

States are serialized through `forge-state` as an ordered list of tagged, versioned,
length-prefixed sections. Because `forge-state` uses one bidirectional `state` function for both
saving and loading (`Nes::state` in `crates/nesemu-core/src/console.rs`), serialization and
deserialization stay aligned.

| Order | Section tag | Version | Owning module | Contents |
|---|---|---|---|---|
| 0 (Dendy only) | `DNDY` | `1` | `console.rs` | Marker section written only on Dendy consoles so PAL and Dendy states cannot cross-load |
| 1 | `CPU ` | `1` | `cpu.rs` | 6502 registers, 2 KiB internal RAM, master clock/frame cycle counters, and pending NMI/IRQ/DMA lines |
| 2 | `PPU ` | `1` | `ppu.rs` | PPU registers, internal latches, 2 KiB nametable RAM, OAM, palette RAM, scanline/dot state, and odd-frame flag |
| 3 | `APU ` | `1` | `apu.rs` | Pulse/triangle/noise/DMC channels, frame counter, length/envelope/sweep counters, and resampler state |
| 4 | `MACH` | `2` | `console.rs` | DMA state, PPU bus state, and controller ports (`version 2` adds ports 3 and 4; `version 1` is still read with ports 3 and 4 reset) |
| 5 | `CART` | board-defined | `board.rs` / `boards/` / `fds/` | Active mapper or FDS RAM Adapter banks, counters, IRQ state, CHR-RAM, PRG-RAM/battery RAM, FDS disk state, and expansion audio. Uses `Board::state_version` (e.g. MMC5 and FME-7 `version 2` add expansion audio while still reading `version 1` as silent) |

In the standalone app, `forge-app` wraps the raw state bytes with an emulator/game header and
integrity checksum so damaged or mismatched files are detected before loading.

## Atomic load and refusal rules

A state is loaded into a fresh working copy of the console and swapped in only when every section
succeeds. A rejected load leaves the running game untouched. A state is refused when:

- it belongs to a different game or fails the app-level checksum;
- a section is truncated, missing, or out of order;
- a decoded value is out of bounds for the loaded cartridge (such as an invalid bank index);
- it came from a different region: NTSC frame lengths differ from PAL/Dendy (checked immediately
  after reading `CPU ` when `extra_scanlines == 0`), and Dendy states carry the leading `DNDY`
  section to distinguish them from PAL.

Because battery/disk save RAM lives inside `CART`, the standalone app automatically backs up the
player's on-disk save file (`<id>.before-state-<n>.sav`, keeping the last ten copies) whenever a
loaded state differs from the current save.

## Changing what is saved

**Existing player savestates must remain readable.** A layout test (`RECORDED` in
`crates/nesemu-core/src/console.rs`) records a structural hash for each board and verifies PAL and
Dendy section shapes:

1. Adding a new board adds a new entry to `RECORDED`; no existing entry may change.
2. An accidental change to an existing layout fails the test and must be reverted.
3. An intentional change bumps the section version (or `Board::state_version` + `added_state`),
   continues reading all older versions, adds a backward-compatibility test, and only then updates
   `RECORDED`.

## Verification

`examples/states.rs` saves a game at two points, reloads each state into a freshly booted console,
and verifies that memory, picture, and sound agree on every subsequent frame. See
[Development](development.md#checking-savestates) and [Testing](testing.md).
