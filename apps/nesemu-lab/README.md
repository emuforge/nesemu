# nesemu-lab (the compatibility lab)

Runs games without a window and with nobody looking, to find out what they do.
What it finds is published through
[nesemu-compatibility](https://github.com/emuforge/nesemu-compatibility) and shown
on [emuforge.org](https://emuforge.org/emulators/nesemu/compatibility/). The
[harness](https://github.com/emuforge/harness) runs it: `./harness library nes
FOLDER`, `./harness sweep nesemu --jobs 8`, `./harness summary nesemu` and
`./harness pack nesemu`.

```
cargo run --release -p nesemu-lab -- help
cargo test -p nesemu-lab
```

It has no `unsafe`. What knows nothing of the NES is
[forge](https://github.com/emuforge/forge)'s.

## Which games

`games.tsv` has the releases that it runs, by the SHA-1 of the ROM or disk image without its
16-byte header (`.nes`, `.fds` or `.qd`). **A game is known by what is in it, and not by its
file's name.** So everyone's results are about the same releases, and nothing that the
[rules](https://github.com/emuforge/harness/blob/main/guides/rules.md#games) leave
out is run or published. It has hashes and names, and no game data. The names are
as in No-Intro's sets.

- A title has one line for each release. Files with the same ROM are one release.
- To add a release, add its line, with the first 8 digits of the SHA-1 at the
  release's end. Check that it was sold while the console was. **Unlicensed games are in the
  list, and pirate copies, later releases and what could be pornographic are not.** A
  title's id never changes once it is published. When another publisher's version of a
  game is a different one, as Tengen's *Tetris* is, it is a title of its own.
- A game whose NES 2.0 header says that it is for PAL or Dendy consoles alone runs
  as on one. Any other game runs as on an NTSC console.
- A game that only ever shows one colour has its last frame as its picture. That is
  no scene, and its result still says that it showed nothing.

## What a run is

Each game runs in a process of its own for 60 of the console's seconds, which takes
much less time. Nothing is pressed until four seconds after the first picture.
Then it presses Start and A in turn, and in the second half it holds right and
presses A and B. A light gun, a Power Pad and a paddle do the same as A. The same
build does the same each time, however many jobs there are, except that a run can
end early when the machine is far too slow.

| Outcome | What happened |
|---|---|
| `running` | it still ran at the end |
| `boot-error` | it could not be started, such as for a board that is not emulated: `mapper16` |
| `fatal` | an instruction stopped the processor |
| `crashed`, `hung` | the emulator failed |

It measures no speed. **How far a game got is a stage, and each one has its evidence:**

| Stage | What shows it |
|---|---|
| `picture` | it showed a picture |
| `responds` | **the controls change the picture.** Every five seconds, the lab goes on from the same state for one second without input, and with each of two. The console always does the same, so whatever differs is what the input did. It tries left and right first, then up and down, and then A and Start. Other devices that are plugged in get two different inputs too. Only the dots that are not the same in all runs are compared, and forge decides whether that is a proof. It can be in a menu |
| `in-game` | the same **with directions**, and an agent or a person saw that it was measured in the game. A demo that Start ends looks like a game, so A and Start are no proof of one. The lab keeps that picture as `control.jpg` |
| `playable` | **it was run to its end by a movie, and an agent or a person saw that ending.** Its authors, license and link are in the result, as its license asks for that. It can still have faults |

What was seen is noted with `nesemu-lab vouch FILE --by agent`, before `pack`. A run
that proves nothing can still be of a game that works: it can have been in a demo or
a story, or its first scene can need something else.

A folder of `--out` (`local/lab`) has a run's record and its pictures, and nothing of
the file that the game was in. `pack` writes what is to be published: the results,
at most two small pictures of each release, and `titles.json` with the titles that
the database does not have yet. **Results need no pictures.**
