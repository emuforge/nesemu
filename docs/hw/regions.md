# NTSC and PAL

| | NTSC | PAL |
|---|---|---|
| Frames a second | 60.0988 | 50.0070 |
| Master clocks in a cycle | 12 | 16 |
| Master clocks in a dot | 4 | 5 |
| Dots in a cycle | 3 | 3.2 |
| Lines in a frame | 262 | 312 |
| Lines of vertical blanking before the picture | 20 | 70 |
| Every second frame a dot shorter, while something is drawn | yes | no |
| The frame counter's interrupt, in cycles after `$4017` | 29,830 | 33,254 |
| Noise and DMC | its own periods | its own periods |

A cycle on PAL is not a whole number of dots. When the PPU catches up, the base
rounds the time up to the next dot, and so does this.

## Which one a game gets

| Header | Console |
|---|---|
| NES 2.0, PAL alone | PAL |
| NES 2.0, NTSC alone, or both | NTSC |
| NES 2.0, Dendy alone | NTSC. **Dendy is not emulated,** and the lab does not run these games |
| the old format (iNES) | NTSC, also for PAL games, as its region flags are not used |

A menu setting for this is missing. The app and the lab both keep the console's
own rate.

## How PAL was checked

All 376 PAL games of a full set were compared with the base in PAL mode, for 3,600
frames each (at `91bb4f5`). Memory was the same after each frame, and so was each of
the 60 pictures of every game that were compared. Savestates passed on 374 of them,
at an earlier commit: the other two need mapper 37, which came later. AccuracyCoin
was run on NTSC only.

Tests check how long frames are, that the samples fit the frames, savestates on
every board, and that a state from the other kind of console is refused. Each kind
of console [has code of its own](../architecture.md#pal).
