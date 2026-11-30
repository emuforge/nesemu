# Testing

No one test shows that a game is right. Each shows something else:

| Test | What it can show | What it cannot |
|---|---|---|
| unit tests | that a part does what its author thinks the hardware does | that this is what the hardware does |
| AccuracyCoin | that timing and odd cases are as on the hardware, with NTSC and mapper 0 | anything about other boards, PAL or Dendy |
| an older build | that a change did not change what games do | that the older build was right |
| the base | that a whole game does the same as on Nestopia | which one is right when they differ, or that both are |
| `states` | that a game goes on from a state as it would have | that the game was right before |
| the lab | that a game started and showed a picture | that it can be played |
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

The tests themselves take about a minute: in them, each line that the core draws at
once is drawn dot by dot too, and has to be the same. **Compiling them takes longer,** as each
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

- **While you work,** use few games (`--every 24` and `--random 900`), so that it
  takes a minute. Add the games of the boards that you changed. Run all of them
  before a change goes to `main`.
- `compare` reports the first frame that differs, and whether it is in memory, the
  picture, the sound or the state. It does not need a quiet computer. `times` does.
- **Movies get further into games than random buttons do.** `tools/movies.py match` finds your games
  for a collection of movies, by hash, and writes its own list for `builds.py`. Movies
  can lose sync here, and then they are still a test that both builds do the
  same. [Which can be used](https://github.com/emuforge/harness/blob/main/guides/movies.md),
  and the credit that is due, is in the harness.
- Keep the lists, movies and results outside of every repository: they have names of
  your games in them.

### The `shadow` switch

```
cargo build --release -p nesemu-dev --features shadow --target-dir target/shadow
../forge/tools/builds.py reload target/shadow/release/nesemu-dev games.json
```

With it, each line that is drawn at once is also drawn dot by dot, in any game. The
program stops at the first one whose picture or state is not the same, or after which
a board that counts lines is not in the same state. It is for developers: it is off by default,
many times slower, and **in no build that is published or measured.** The core's tests
always do it.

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
