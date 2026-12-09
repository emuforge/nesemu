# Architecture

## The parts

| Part | What it is |
|---|---|
| `crates/nesemu-core` | the console. It has no window, sound device, gamepad, clock or files, and no `unsafe` |
| `apps/nesemu` | what the NES is, for [forge](https://github.com/emuforge/forge)'s standalone app (`forge-app`): its buttons, settings and devices. The whole app is forge's |
| `apps/nesemu-lab` | [the compatibility lab](../apps/nesemu-lab/README.md), without a window |
| `apps/nesemu-libretro` | nesemu as a libretro core: one line, which gives forge's adapter the app's core |

A front end loads a game with `console::load`, and then uses the `Nes` trait: it
gives `run_frame` an `Input`, and takes the picture and the sound that the frame
made. `rate` says how many frames there are in a second. **The same game, input and
first memory give the same output on every machine.** Its libretro core is forge's adapter over
the app's console (`apps/nesemu-libretro`), and emuforge's shared interface for cores is not here
yet ([Status](status.md)).

Inside the core:

| File | What is in it |
|---|---|
| `cpu.rs` | the processor, and `Wires`: the time, the interrupt lines and the console's memory |
| `ppu.rs`, `palette.rs` | the picture, and its colours |
| `apu.rs`, `sound.rs` | the sound unit as a program sees it, and what is heard |
| `console.rs` | what is at each address, DMA, frames, loading a game and savestates |
| `board.rs` | headers, the `Board` trait, NROM, and PAL and Dendy consoles |
| `region.rs` | the numbers of each kind of console |
| `boards.rs`, `boards/` | all other boards |
| `input.rs` | what can be plugged in |

## Time

Time is counted in **master clocks since the frame began**. On NTSC a cycle of the
processor is 12 of them and a dot of the picture is 4. On PAL they are 16 and
5, and on a Dendy 15 and 5.

**The processor goes first, and the rest catches up.** The PPU stands still until
something could see it: a read or write of its registers, a change of the banks that
it sees, or the frame's end. It then runs to that moment, a whole line at once where
nothing can be seen within it, and otherwise dot by dot. **Several things can let the
processor go on for longer** ([Performance](performance.md)), and none changes what
it sees. This is the base's model, and `cpu.rs` follows it access by access, as what matters is *when* in
an instruction each access happens.

**Catching up too often is wrong too.** Games can differ when the PPU catches up at
a write that cannot change what it sees. So `before_write` says, for each write,
whether it has to, and how many dots further. Three games with Jaleco boards showed
this: they differed from the base until the PPU caught up only for writes that
change the patterns.

## Boards

A board is a type parameter of the console, so that most boards get code of their
own, with direct calls. Constants of the `Board` trait turn on what only some need:

| Constant | For boards that | Example |
|---|---|---|
| `WATCHES` | see the PPU's addresses. Without `LINES`, the PPU keeps up after each instruction | Oeka Kids |
| `LINES` | watch them only to count when line 12 rises, and say how many more times it has to (`rises_left`) | MMC3 |
| `COUNTS` | count the processor's cycles | FME-7, VRC4 |
| `TIMED` | count cycles, and say when they can interrupt (`interrupts_from`). Without it, they count after each instruction | FME-7, VRC4 |
| `SEES_PPU` | have to know what the PPU is doing | MMC5 |
| `STEADY` | change nothing when patterns and name tables are read, and can say where they are | most boards |
| `KEYED` | are `STEADY`, and say which banks a line comes from, so that it can be kept | most boards, but not Namco 163 |
| `PLAIN` | are `STEADY`, change nothing when the program is read, and need nothing after each instruction | most boards |

**A new board is right first.** `Banked` sets the last three when its mapper has no
`READS` and, if it watches the PPU, has `LINES`. It sets `TIMED` with `COUNTS`, where the
default time is now, and so after each instruction. **A time that is too early only costs time,
and one that is too late is a fault.**

Most boards only switch banks. They are a `Mapper` in `Banked<M>`, which has the
memory, the banks, the name tables and the battery. Namco 163, MMC5, NROM and QTa do
more than that, and are a `Board` themselves.

### Which boards share code

A copy of the whole console for every board makes the app large and its build slow. **So banked
mappers that do not watch the PPU or act on reads share code** (`boards/shared.rs`), keeping
`Memory` directly inline in `Banked` so program fetches and pattern/name-table reads are direct,
while register writes and cycle counting go through a pointer. There is one copy for those that
count cycles, and one for those that do not (including MMC1, UxROM, CNROM and AxROM).

These boards keep dedicated code of their own:

- **NROM, MMC5, Namco 163, VRC5 (QTa) and FDS**, which implement `Board` directly rather than
  `Banked<M>`;
- every banked mapper that watches the PPU (`Mapper::WATCHES`, such as MMC3, MMC3-like boards,
  RAMBO-1, TC0190 with IRQ, Oeka Kids and FC-001);
- every banked mapper asked on each read (`Mapper::READS`: MMC2/MMC4, Sunsoft-4, Maxi 15's D-1012
  and G-0151);
- **FME-7**, whose games were slower when shared.

A mapper that watches the PPU or has `READS` cannot be shared: that does not compile. **Measure
before sharing another one, or giving one code of its own.**

### PAL and Dendy

NTSC, PAL and Dendy share the same compiled console copies: the console stores its `Region` at
runtime and reads `cycle` and `dot` lengths from it (and `Wires`), while sound takes its tables
when the console is made. Every board keeps its full set of shortcuts on all three regions.

## Pictures and sound

The picture is 256 by 240 values. Each has a colour in 6 bits, and above it the 3
bits that tint the whole picture. `palette.rs` makes red, green and blue of them.
There is one channel of sound, with 48,000 samples a second. Its times are whole
numbers, so every machine makes the same samples.
