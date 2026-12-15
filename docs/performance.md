# Performance

nesemu does as little as it can for each frame, **and what it puts out is the same
to the last bit.** It is not a trade of accuracy for speed. Each shortcut is taken
only while nothing could see it, and otherwise the exact code runs. A shortcut that
changes a byte of memory, a dot, a sample or a savestate is a fault, however fast it is.

It is all safe Rust (`#![forbid(unsafe_code)]`), with no generated machine code. No
shortcut knows any game, and none needs a special kind of CPU or a setting.

## The idea

**Find out when something can next be seen, and do nothing exactly until then.** An
emulator that is exact usually keeps every part in step all the time. Here, each part
says how long it can be left alone. That time can be too early, which only costs
time. **It is never too late.** What a game does can make it earlier, and then it is
found again.

## The picture

| What is done | Why the result is the same |
|---|---|
| **A whole line is drawn at once,** 8 dots at a time in one 64-bit number, when nothing stops within it | Nothing can be seen or changed in between. If anything is unusual, the line is drawn dot by dot. The sum that makes 8 dots was checked for all 262,144 inputs |
| **The rest of the line too:** fetching sprites and the next line's first tiles | The same. Every value that is left on the bus or in a register is what the exact code leaves |
| **Sprites are cached per line** across catch-ups and frames | The 240-line bitmask is rebuilt only when OAM changes (writes, DMA, or corruption), sprite height changes, or a state is loaded. A line with 8 or more still takes the exact search, with the chip's faults |
| **Fast lines composite sprites in place** | Background dots are sliced directly from the fetched tile row without a 256-byte copy, sprite-free lines return before clearing the overlay buffer, and the left-8 clipping mask check is hoisted when it matches the rest of the line |
| **Name tables and pattern banks are found once a line** | They cannot change in a line that is drawn at once. It is only for boards where reading changes nothing |
| **A line that is as it was in the last frame is kept** | Its scroll, tiles, banks, sprites and settings are the same. Rows of name tables, banks of patterns and the colours each know when they last changed. A hit of sprite 0 is kept with it. Loading a state forgets all lines |

## Time

| What is done | Why the result is the same |
|---|---|
| **A game with MMC3's counter runs ahead** until just before its earliest possible interrupt. The PPU used to catch up after each instruction | The counter says how many more counts it needs. Counts come only when address line 12 rises at least 16 dots after it last did, so there is a limit for each line. It has one for tall sprites in both tables too. A write that matters finds it again. Near the frame's end the PPU keeps up as before, since the NMI and a shorter frame can be seen there |
| **Chips that count cycles** say which cycle interrupts, and count all the cycles before it with one sum | Each register catches the counter up before it changes. VRC's counter of lines has a formula: `(dots + 3 * cycles) / 341` |
| **Reading `$2002` does not make the picture catch up** while none of its flags can change | Sprite 0 is only hit in lines after those that find it, and not left of its place. Too many sprites need a line with 8. Vertical blanking comes at the end. The exact code takes over 40 dots earlier. Clearing the flag, the write toggle and the old bits that fade are exact. What `$2004` gives while the picture is drawn depends on where the PPU is, so it first goes to where the last read of `$2002` would have left it |
| **An idle DMC stops waking the scheduler** | When the delta modulation channel has no playing byte, no buffered byte, and zero bytes left, stepping its clock only advances `dmc_at` and `dmc.bits` with no side effects, and all NTSC and PAL rates are even so put/get cycle parity is invariant. Omitting it from the scheduler and catching up in O(1) before `$4010`, `$4015`, and frame end lets CPU wait-loop skips span full intervals instead of stopping every 54 to 428 cycles. A random-state test compares O(1) catch-up with single-bit steps across NTSC, PAL, and Dendy |

## The processor

| What is done | Why the result is the same |
|---|---|
| **A loop that waits is passed at once,** whatever is in it | When the processor goes back in the program, all its registers and flags are the same as the last time, and nothing else happened: no device, no change of memory and no interrupt. The same would happen until the next event, and the last time around is always run. Reads of `$2002` can be in it, as above |
| **An instruction's bytes are read together,** with one look at the bank | Reading the program changes nothing on these boards, and a write that changes a bank comes last. What is in RAM, or goes past the end of a bank, is read byte by byte |

That last one is small, and made whole frames about a fifth faster. It replaced a
table of decoded instructions, which needed 192 KB and was no faster where both were
tried. Most of that table's gain came from **keeping an instruction's bytes in the
computer's registers,** and not from decoding them early. Looking for events after
groups of instructions, and not after each one, gave about 1%. It was left out.

## Sound and states

| What is done | Why the result is the same |
|---|---|
| **Sound goes from change to change.** Most samples have no change in them | The weights, the filter and their whole numbers are the same. Silent noise makes up to 56 steps with one formula, which a test compares with single steps |
| **States are copied in blocks,** into memory that is used again | The bytes are the same. This is forge's, for all emulators |
| **Frames can run without a picture or sound** (`Nes::set_headless`), for programs that try many inputs | All that a game can see is the same. A light gun sees the picture, so it is still made when one is plugged in |

## The app's sound

On Linux, the app's sound now goes to PulseAudio and PipeWire through forge's own small client.
The client library it used before cleared 1 MiB before each read of the sound server's messages,
469 times a second, and asked the server for the time after each request. Now there is one read and
one write for each of the 94 requests a second. The core and its sound are the same.

| % of one CPU core | Before | After |
|---|---|---|
| The whole app | 3.70 and 3.69 | 2.49 and 2.43 |
| Its sound threads | 1.37 and 1.41 | 0.17 and 0.13 |

This is the app's CPU time, with the kernel's, in two alternating runs of each build on one computer
on 2026-12-01: *Super Mario Bros.* from power-on without buttons, for 22 seconds at normal speed, in a
window. No frame was late. Music was playing in another program. The sound was not judged by ear for
these numbers, and its delay was not measured. The old client also stopped for good when a signal
interrupted its wait, as when the app is stopped and goes on. The new one goes on.

## Which boards get what

Each board says what it needs with constants
([Architecture](architecture.md#boards)), so a new board starts exact, and gets a
shortcut once its constants say that this is safe. In the licensed games of the lab's
list, 98% of the files get all of the above, but for one: Namco 163 keeps no lines.

| Board | What it does not get |
|---|---|
| MMC5 and QTa (547) | nearly all of it: they have to know what the PPU does |
| MMC2, MMC4 and Sunsoft-4 | passed waits, bytes read together, and what is found or kept for each line. Reading can change their banks |
| Maxi 15 (234) and Oeka Kids (96) | the same. Oeka Kids also watches the PPU, so it draws no whole lines |

## How it is known to be the same

**Being fast is easy, and being exact as well is the work.** So each change is
compared with the core from before it. [Testing](testing.md#after-a-change-for-speed)
has the commands and the results.

1. **Each frame's memory, picture, sound and savestate** have to be the same as from
   the older core, in whole games.
2. **Lines that are drawn at once are compared with the same lines drawn dot by dot.** A
   test does that for a picture with many sprites. With the `shadow` feature, it can be
   done for every line of any game, with all that the PPU saves. It is off in every
   build that is published or measured.
3. **Times that are found ahead have tests of their own.** With random sprites and
   settings, `$2002` never changes and line 12 never rises too often before them. RAMBO-1's
   counter has the same kind of test. Games alone do not show this: in a trial, a
   fault in the rule for too many sprites changed nothing in 340 runs of games and 25
   movies. **And nothing finds everything:** only the run of all games found that six of
   them were not the same, as below.
4. **States are loaded in the middle of games,** after something else was drawn.

## Measured speedup (idle DMC and PPU line cache pass)

Comparing `cdd8271` (before idle-DMC O(1) catch-up, cached per-line OAM bitmask, and in-place fast line compositing) against `1b8565b` on an AMD Ryzen 9 5950X running Linux, pinned to one CPU core (`taskset -c 4`, 3 alternating rounds, quiet idle CPU, self-check noise floor `1.001x`). Each title ran 3,600 frames with `--random` for timing, and 2,400 frames with `builds.py compare --headless` and `builds.py reload` for verification (**14/14 titles matched bit-for-bit on memory, picture, sound, state, headless core, and savestate reload with zero diffs**):

| Game | Mapper / System | `cdd8271` | `1b8565b` | Speedup |
|---|---|---|---|---|
| Super Mario Bros. | NROM | 59.3 us | 54.8 us | 1.082x |
| Tetris | MMC1 | 39.1 us | 34.4 us | 1.134x |
| The Legend of Zelda | MMC1 | 54.8 us | 50.0 us | 1.096x |
| Metroid | MMC1 | 54.4 us | 50.7 us | 1.074x |
| Mega Man | UxROM | 52.1 us | 46.7 us | 1.118x |
| Castlevania | UxROM | 92.0 us | 85.5 us | 1.075x |
| Gradius | CNROM | 96.7 us | 87.0 us | 1.111x |
| Super Mario Bros. 3 | MMC3 | 95.5 us | 61.1 us | 1.564x |
| Kirby's Adventure | MMC3 | 128.9 us | 104.4 us | 1.234x |
| Castlevania III | MMC5 | 544.3 us | 534.1 us | 1.019x |
| Journey to Silius | Sunsoft | 85.3 us | 79.7 us | 1.070x |
| Gimmick! | Sunsoft 5B | 97.8 us | 83.1 us | 1.176x |
| Super Mario Bros. 2 | FDS | 164.4 us | 158.4 us | 1.038x |
| Akumajou Dracula | FDS | 169.5 us | 170.0 us | 0.997x |

**Geometric mean speedup is 1.121x** (-10.8% frame time, median `1.089x`, min `0.997x` within noise floor, max `1.564x`, `-7.12%` geomean user instructions). Gains are universal (+6.6% to +11.8%) across standard NES mappers, with the largest speedups on MMC3 and wait-loop-heavy titles where idle DMC previously broke wait skips (Super Mario Bros. 3 at 1.564x, Kirby's Adventure at 1.234x, Gimmick! at 1.176x), and near-flat on MMC5 and FDS.

## What was tried and is not here

| What | What happened |
|---|---|
| Choosing colours with masks, for the compiler to vectorize | slower |
| AVX2 instructions to look colours up | about 11% faster in one test. They need `unsafe` and a newer CPU |
| Link-time optimization over all crates | slightly slower |
| Compiling a game's program to machine code (a recompiler) | in one game, about a quarter less time than before waits of all kinds were passed, and half as much without a picture. Everyone would have to compile their own games, as the result contains them. Timing has to be exact for each access all the same |
| Looking colours up on the graphics card | about 0.2% of one CPU core at 60 frames a second, and slower when OpenGL runs in software |
| Running many copies of a game in lockstep, with vector instructions | an estimate of at most 1.6 times as fast for a whole frame. Each copy needs its own PPU |

## Looking for more

- **Use whole movies of games, and not a title screen:** a title screen often does
  little but wait. Look at pictures to see that the movie still plays the game.
- **Count before you build:** how many instructions are in waits, how many lines did
  not change, how many samples have no change. Counts do not depend on what else the
  computer does, as times do.
- **Compare times only with the version before, on the same quiet computer,** with
  both versions in turns. Differences of one or two percent are noise.
- **Find out why something is faster.** The first reason that comes to mind can be
  wrong, as it was for the table of decoded instructions above.
