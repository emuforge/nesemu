# Savestates

A state has everything that can change. It does not have the cartridge's programs
or patterns that cannot be written, what is plugged in, or what the player does.

## How a state is made

It is a list of sections, each with a name, **a version of its own** and its
length. `forge-state` writes and reads them with the same function, so what is saved
and what is loaded cannot drift apart.

| Section | What is in it |
|---|---|
| `CPU ` | the processor, its memory, the time and the interrupt lines |
| `PPU ` | the picture's registers and memories |
| `APU ` | the sound unit, and what is being heard |
| `MACH` | DMA, the PPU's own bus and the controllers. Version 2 added the third and the fourth controller, and version 1 is still read |
| `CART` | the board, with its banks, counters and memories. **Its version is the board's own** (`Board::state_version`). MMC5's and FME-7's version 2 added their sound, and version 1 is still read, with silence |

In the app, a file also names the emulator and the game, and has a sum that finds
damage.

## What is refused

A state is loaded into a copy of the console. **The copy takes its place only when
all of it was right,** so one that is refused changes nothing. It is refused when:

- it is another game's, or its sum is wrong (in the app);
- it ends too soon, or a section is not the one that should be there;
- a value cannot be, such as a bank that is not in the cartridge;
- it is from another kind of console. NTSC's frames have lengths that PAL's and
  Dendy's do not, and each state has the length of its frame. PAL and Dendy have the
  same ones, so only a Dendy's state starts with a section `DNDY`.

## Changing what is saved

**A state that somebody has must still load.** A test has a number for the layout of
each board (`RECORDED` in `console.rs`), and fails when one changes. It also checks
that a PAL console saves the same things, and that a Dendy does not.

1. When only a new board was added, add its number. No other number may change.
2. When an old one changed and you did not mean it, undo that.
3. When you did mean it, **give the section a new version and still read the old
   one,** with a test that loads an old state. Only then record the new number.
   What is new on one board goes in its `added_state`, so that no other board changes.

## Checking it on games

`examples/states.rs` saves a game at two points, and loads each state into a console
that was just turned on. Both consoles then have to agree after every frame, in
memory, picture and sound. [Testing](testing.md) says how to run it.
