# Testing

No one test shows that a game is right. Each shows something else:

| Test | What it can show | What it cannot |
|---|---|---|
| unit tests | that a part does what its author thinks the hardware does | that this is what the hardware does |
| AccuracyCoin | that timing and odd cases are as on the hardware, with NTSC and mapper 0 | anything about other boards, PAL or Dendy |
| an older build | that a change did not change what games do | that the older build was right |
| the base | that a whole game does the same as on Nestopia | which one is right when they differ, or that both are |
| `states` | that a game goes on from a state as it would have | that the game was right before |
| the lab | that a game showed a picture, and that its controls change it | that it can be played to its end, without a movie that does that |
| a person | that a game can be played | what they did not try |

## Before every push

```
tools/check.sh
```

It checks the format, runs `clippy` and all tests, checks the licenses of the crates,
runs the tests of the tools, and checks this documentation. To run only the core's tests:

```
cargo test -p nesemu-core
cargo test -p nesemu-core vrc6       # only those with this in their names
```

The tests themselves take about ten seconds. **Compiling them takes longer,** as each
board with [code of its own](architecture.md#which-boards-share-code) adds a copy of
the console for NTSC and another for PAL. On a busy machine it can take a minute or two. Set
`CARGO_BUILD_JOBS` and `RUST_TEST_THREADS` when the machine has other work to do.

## AccuracyCoin

All 147 tests of AccuracyCoin (commit `fa5e1346`) pass, as they do on the base, also
without a picture or sound. The run is not in CI yet. **It tests the console with NTSC
and mapper 0, and no other cartridge,** so it cannot show that other boards, PAL or
Dendy are right.

```
cargo build --release -p nesemu-dev
tools/accuracycoin.py FOLDER target/release/nesemu-dev            # and --headless
```

`FOLDER` is where [AccuracyCoin](https://github.com/100thCoin/AccuracyCoin) is.

## After a change for speed

A change for speed may not change anything that games do. **Compare it with the
core from before it,** in whole games: `nesemu-dev` runs the core without a window,
and forge's
[`tools/builds.py`](https://github.com/emuforge/forge/blob/main/tools/builds.py)
compares two builds of it. `builds.py -h` has all the options. How to look for such
changes is in [Performance](performance.md#looking-for-more) and in
[the playbook](https://github.com/emuforge/harness/blob/main/guides/playbooks/optimize.md).

```
cargo build --release -p nesemu-dev          # the old commit: keep a copy as OLD
cargo build --release -p nesemu-dev          # the new one: keep a copy as NEW

../forge/tools/builds.py cases games.json --games GAMES --end .zip -- --random 3600
../forge/tools/builds.py compare OLD NEW games.json --out results.jsonl --headless
../forge/tools/builds.py reload NEW games.json
../forge/tools/builds.py times OLD NEW games.json --quiet
```

- **Keep it to a minute or two:** few games (`--every 24` and `--random 900`), and those of
  the boards that you changed. That is enough for a commit or a push. **Running all
  games and movies is not part of that.** It takes half an hour or more. Like
  [`shadow`](#the-shadow-switch), it is for owners and maintainers, together with the full
  sweep that brings the compatibility information up to date.
- `compare` reports the first frame that differs, and whether it is in memory, the
  picture, the sound or the state. It does not need a quiet computer. `times` does.
- **Movies get further into games than random buttons do.** `tools/movies.py match` finds your games
  for a collection of movies, by hash, and writes its own list for `builds.py`. Movies
  can lose sync here, and then they are still a test that both builds do the
  same. [Which can be used](https://github.com/emuforge/harness/blob/main/guides/movies.md),
  and the credit that is due, is in the harness.
- Keep the lists, movies and results outside of every repository: they have names of
  your games in them.

### What was compared for the change that made the core fast

The fast core (with the boards of unlicensed games, at `a1b806f`) was compared with the core
from before it (`f2e17ac`): each frame's memory, picture, sound and state, and then,
without a picture or sound, all that a game can see.

| What | Result |
|---|---|
| 225 movies, with 10 s after each | 220 ran on both: 10,389,389 frames, all the same. The older core does not have the boards of the other 5 |
| 2,379 licensed games, 3,600 frames each with random buttons | 2,373 the same. Five differed in one byte of the state in 3 to 22 frames, and one only without a picture, in 7 frames |
| 202 games as on a Dendy, 3,600 frames each | all the same |
| `shadow`, 600 frames of each of the 2,379 games | no line differed |
| AccuracyCoin | 147 of 147, also without a picture and with `shadow` |

**Both causes were then fixed, each with a test.** Reading `$2004` while the picture was drawn
used the line where the PPU was, and that was one line back when reads of `$2002`
had not made it catch up. And without a picture, a light gun could not see one. After that, these six
games were the same, and so were 340 shorter runs, 25 movies (up to 15,000
frames each) and states loaded in the middle of those. AccuracyCoin passed all
147 again. **The full comparison was not run again after these fixes.** The runs
with the older core do not test the new boards, as it does not have them. Most of their
games were [compared with the base](hw/differences.md).

### Games that were run to their end

`nesemu-dev shot` (at `031d039`) ran 222 of the 225 movies with their start moved by -1, 0, 1 and 2
frames, and took pictures from after their last input. The other three are for boards that nesemu
does not have. **In eleven releases of ten games the ending was seen:**

| Game | Movie | Start |
|---|---|---|
| Advanced Dungeons & Dragons - Heroes of the Lance (USA) | [4147M](https://tasvideos.org/4147M) | 0 |
| Commando (USA) | [6736M](https://tasvideos.org/6736M) | 0 |
| Dragon's Lair (USA) | [4957M](https://tasvideos.org/4957M) | 0 |
| Ikari Warriors (USA) | [3450M](https://tasvideos.org/3450M) | 1 |
| Jaws (USA) | M100174 in [the archive](https://github.com/ToolAssisted-run/archive) | 0 |
| Kung Fu (Japan, USA), its first round | [6908M](https://tasvideos.org/6908M) | 1 |
| Mighty Bomb Jack (USA) | [5847M](https://tasvideos.org/5847M) | 0 |
| Mighty Bomb Jack (Japan) | [6472M](https://tasvideos.org/6472M) | 0 |
| Rush'n Attack (USA) | [499M](https://tasvideos.org/499M) | -1 |
| Super Spike V'Ball (USA), the world cup | [3646M](https://tasvideos.org/3646M) | 0 |
| Zelda II - The Adventure of Link (USA) | [3225M](https://tasvideos.org/3225M) | 0 |

Who made each one, and its license, is on the game's page on emuforge.org. The others
mostly lose sync, which says nothing about whether those games can be played. About half of them hold
opposite directions, which nesemu does not pass on.

### The `shadow` switch

```
cargo build --release -p nesemu-dev --features shadow --target-dir target/shadow
../forge/tools/builds.py reload target/shadow/release/nesemu-dev games.json
```

With it, each line that is drawn at once is also drawn dot by dot, in any game. The
program stops at the first one whose picture or state is not the same, or after which
a board that counts lines is not in the same state. It is for developers: it is off by default,
many times slower, and **in no build that is published or measured.** One of the core's
tests always compares both ways of drawing.

### The `firmware` switch (FDS BIOS boundary watching)

```
cargo build --release -p nesemu-dev --features firmware
target/release/nesemu-dev handoff GAME.fds --firmware BIOS.bin --frames 900
target/release/nesemu-dev compare GAME.fds --firmware BIOS.bin --frames 1000 --auto-flip
../forge/tools/firmware.py run target/release/nesemu-dev cases.json /tmp/fds-run --firmware BIOS.bin -- --frames 1000 --auto-flip
../forge/tools/firmware.py rank /tmp/fds-run
```

For developers who have dumped their own Famicom Disk System BIOS (`guides/firmware.md` in the
harness). With `--features firmware`, `nesemu-dev` can run a game on that dump and watch calls
into `$E000–$FFFF` at the boundary against our [clean-room FDS BIOS](hw/fds-bios.md). The switch
is off by default, exists only in `nesemu-dev` and core hooks, and is never enabled in the app,
lab, libretro, wasm or published builds. Keep comparison reports outside the repository.

## Savestates

```
cargo build --release --example states
unzip -p GAME.zip '*.nes' | target/release/examples/states -
```

It says how many games were the same, and how many failed or were refused. It
only reads games.

## The base

forge's `forge-bench` runs a game on both emulators, and compares the memory after
each frame and some of the pictures. It can compare sound and speed too. How to do
that, and what to look at first when something differs, is in
[compare with the base](https://github.com/emuforge/harness/blob/main/guides/playbooks/compare-with-base.md).
What it finds about the base's project is not published, and neither is any
comparison of speed or quality.

At `522fd33`, a full set of 2,379 games was compared in memory, for 3,600 frames
each:

| Games | Result |
|---|---|
| 2,308 | the same in memory after each frame. 8 of them differ in pictures, and only until [their name tables](hw/files.md#when-the-header-is-wrong) are turned around |
| 59 | not the same. 49 have a header that names [a device that is not here](hw/input.md#what-is-not-emulated), and 2 more are for the Power Glove. For 5, [the header and the base's list differ](hw/files.md#when-the-header-is-wrong). The other 3 are the [*Karaoke Studio* games](hw/differences.md#what-is-not-known) |
| 12 | not compared, as the base does not start them. They all start here |

No game was worse than at `91bb4f5`, before the sound of MMC5 and 5B and the
[Famicom's four-player adapter](hw/input.md#four-players). That adapter is why 3 more
are the same. AccuracyCoin passed all 147 tests.

**Use the same console, devices and volumes on both.** To run one as PAL or Dendy
needs the base in that mode, and [the base's front end](hw/apu.md#cartridges-with-sound) changes the
volume of a cartridge's sound. Where they differ,
[the differences](hw/differences.md) have what is known.

## The lab

[The lab](../apps/nesemu-lab/README.md) runs each game for a minute of the console's
time, with nobody looking. Its results are on the
[compatibility pages](https://emuforge.org/emulators/nesemu/compatibility/). A game
that only ever shows one colour has its last frame as its picture, and its result
still says that it showed nothing. How to run it is in the
[sweep playbook](https://github.com/emuforge/harness/blob/main/guides/playbooks/sweep.md).

## The app

[Test the app](https://github.com/emuforge/harness/blob/main/guides/playbooks/test-app.md)
on a hidden screen after a change to the menu, controls, saves, window or sound. To
check its speed, run it for a number of frames:

```
target/release/nesemu --volume 0 --data-dir /tmp/nesemu-test --frames 600 GAME
```

It says how long that took, how many frames were late, and how often there was too
little sound. 600 frames should take about 10 seconds on NTSC, and about 12 on PAL.
