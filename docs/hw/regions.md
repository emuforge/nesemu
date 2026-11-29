# NTSC, PAL and Dendy

`region.rs` has the numbers of each console. A **Dendy** is a copy of the Famicom for
televisions like Europe's. It runs games for NTSC, with fewer frames a second.

| | NTSC | PAL | Dendy |
|---|---|---|---|
| Frames a second | 60.0988 | 50.0070 | 50.0070 |
| Master clocks in a cycle | 12 | 16 | 15 |
| Master clocks in a dot | 4 | 5 | 5 |
| Dots in a cycle | 3 | 3.2 | 3 |
| Lines in a frame | 262 | 312 | 312 |
| Idle lines between the picture and vertical blanking | 1 | 1 | 51 |
| Lines of vertical blanking before the line that is before the picture | 20 | 70 | 20 |
| Every second frame a dot shorter, while something is drawn | yes | no | no |
| The frame counter's interrupt, in cycles after `$4017` | 29,830 | 33,254 | 29,830 |
| Noise and DMC periods, in cycles | NTSC's | PAL's | NTSC's |
| Two reads of `$2007` in a row are one | yes | no | no |

A cycle on PAL is not a whole number of dots. When the PPU catches up, the base
rounds the time up to the next dot on PAL and Dendy, and so does this.

**The last row is not known for PAL and Dendy.** The base says that a read is right
after another when they are at most 12 master clocks apart. That is a cycle on NTSC,
and less than one on the others. Nothing that was found shows what they do, so this
is the same. No game that was compared needs it.

## Which one a game gets

| Header | Console |
|---|---|
| NES 2.0, for one of them alone | that one |
| NES 2.0, for both NTSC and PAL | NTSC |
| the old format (iNES) | NTSC, also for PAL games, as its region flags are not used |

A front end can choose another one with `console::load_in`. In the app, that is the
setting `Region`, which is used after a reset. The lab goes by the header. Both keep
the console's own rate.

## How they were checked

Each game ran for 3,600 frames, with the base in the same mode. Its memory was
compared after each frame, and 60 of its pictures.

| | Games | Result |
|---|---|---|
| PAL | all 376 PAL games of a full set | all the same |
| Dendy | 202 NTSC games on 61 mappers, all of them the same as the base on NTSC | all the same |

Savestates passed on 374 PAL games, at an earlier commit. They were not checked on
games as Dendy. AccuracyCoin was run on NTSC only.

Tests check how long frames are, that the samples fit the frames, savestates on
every board, and that each console refuses the states of the others
([Savestates](../savestates.md)).
[How each console's code is made](../architecture.md#pal-and-dendy) is with the
architecture.
