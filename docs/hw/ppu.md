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

**nesemu's own colours are measured, and computed** (`palette.rs`), with the three bits of
`$2001` that tint the picture. No table of colours is copied. There is no NTSC filter.

- **The signal:** the PPU makes composite video itself, each colour a square wave between two
  voltages. `palette.rs` makes that wave from the voltages that were measured on a console, and
  its phases ([NTSC video](https://www.nesdev.org/wiki/NTSC_video), by lidnariq and others), and
  decodes it as the page's formulas from SMPTE 170M do. Emphasis attenuates the waves that the
  page names.
- **What a television adds:** black 7.5 IRE above blanking, as on a US set; the 2C02G's
  differential phase distortion, about 5 degrees a row; and one strength of colour, **fitted to
  a capture of a console:** FirebrandX's "Composite Direct", which they describe as an unmodified
  capture of a front-loader NES's composite output. The 60 colours other than `$xD` to `$xF` are
  6.2 levels of 255 from it (RMS). The sky of *Super Mario Bros.* (`$22`) is 144, 137, 255.
- **PAL and the Dendy:** their hues come 15 degrees before NTSC's, as a PAL set's delay line
  decodes them, and PPUMASK's red and green bits are swapped. Their levels were not measured, so
  the 2C02's are used (a guess).
- **No palette is the one that is right.** The console sends a signal, and each television
  makes its own colours of it ([NESdev](https://www.nesdev.org/wiki/PPU_palettes)).
  AccuracyCoin does not test colours. **Other palettes are an extra** (`extras/palettes`): the
  base's, by name, and the player's own `.pal` files ([using nesemu](../using.md#palettes)).
- **Until 2026-12-05 they were the base's canonical decoder's,** which is now one of the extra's
  palettes ("Canonical").
