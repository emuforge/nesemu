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

`palette.rs` makes colours as Nestopia's canonical decoder does, with the three bits
of `$2001` that tint the picture. There is no other palette, and no NTSC filter.

- **It was wrong until 2026-11-30:** every hue was turned by 15 degrees. The sky of *Super Mario
  Bros.* (`$22`) was purple (172, 130, 255), and is 146, 144, 255 on the base and now here. An earlier
  comparison missed it, as it looked at one byte of each dot. Then all three bytes were the same in
  80 pictures from 16 games, with 46 colours. The colours that the tints make were not compared that way.
- **No palette is the one that is right.** The console sends a signal, and each television
  makes its own colours of it
  ([NESdev](https://www.nesdev.org/wiki/PPU_palettes)). The base's core can choose others, and
  starts with another one. AccuracyCoin does not test colours.
