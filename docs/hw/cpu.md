# The processor

The 2A03 and its PAL version, the 2A07, have a 6502 without decimal mode. `cpu.rs`
is ported from Nestopia.

## What is there

- **All 256 instructions,** with those that are not official. Some of those stop the
  processor, and then only a reset or turning it off helps. The lab calls that
  `fatal`.
- **Each access at its own time,** with the reads whose result is not used. They can
  be seen: a read of a register can change it.
- **Interrupts,** with the moment in an instruction at which each is looked for. An
  interrupt is seen one and a half cycles after it was asked for. A branch within a
  page looks for them earlier than other instructions do.

## DMA

Sprite DMA copies 256 bytes to the picture's sprites. Sample DMA gets a byte for the
sound's delta modulation channel. They take cycles from the processor, can meet each
other, and can repeat a read that they interrupt. They are in `console.rs`, as they
use everything that can be reached by address.

Cycles that DMA takes at the end of a frame count for boards that count cycles, too.

## Memory

| Address | What is there |
|---|---|
| `$0000-$1FFF` | 2 KiB of memory, four times |
| `$2000-$3FFF` | the picture's eight registers, again and again |
| `$4000-$4017` | sound, DMA and controllers |
| `$4020-$FFFF` | [the cartridge](mappers.md) |

Where nothing answers, what is read is what was last on the bus. **Memory is all
zeros when the console is turned on.** On a console it is not always the same, and a
few games depend on it. *Minna no Taabou no Nakayoshi Daisakusen* is one: the first
version shows one colour with zeros, and runs with the other values that were
tried, such as `$FF`. Its Rev 1 runs with zeros. `console::load` takes the value, and
the app has no setting for it.
