# The picture

The PPU (2C02, or 2C07 on PAL, and a copy on a Dendy) draws 256 by 240 dots. `ppu.rs` is ported from
Nestopia, and works one dot at a time. **There is no fast version yet.** One has to
agree with this one.

## What is there

- The background and sprites, with their fetches at the dots where the chip does
  them. Cartridges can see those addresses.
- Choosing the sprites of each line, with the limit of eight and the chip's faults in
  its overflow flag. On the line before the first, only the low eight bits of its
  number are compared: that makes it line 5, or 55 on PAL and Dendy.
- Registers that stay deaf for a while after the console is turned on.
- What happens when a register is read or written while the picture is drawn, and
  the race between reading `$2002` and the start of vertical blanking.
- The PPU's own data bus, whose bits fade after 600,000 cycles.
- On NTSC, every second frame is a dot shorter while something is drawn.

## Name tables

There are 2 KiB of them in the console, so four tables on the screen are two that
are there twice. A cartridge decides how:

| Arrangement | `$2000` `$2400` `$2800` `$2C00` |
|---|---|
| side by side ("vertical mirroring") | 0 1 0 1 |
| one above the other ("horizontal mirroring") | 0 0 1 1 |
| one screen | all 0, or all 1 |
| four screens, with memory on the cartridge | 0 1 2 3 |

Some boards change this, and some can have name tables in their own patterns or
memory ([mappers](mappers.md)). **If a header has the two ways mixed up, the picture
is wrong.** nesemu follows the header, unless the board chooses the arrangement. Those
boards start side by side, unless they have four screens or start with something
else. *Juvei Quest* reads a table that it has not cleared if they do not.

## Colours

`palette.rs` makes colours as Nestopia's standard decoder does, with the three bits
of `$2001` that tint the picture. There is no other palette, and no NTSC filter.
