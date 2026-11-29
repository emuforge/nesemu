# Status

What works today, and what does not. `ROADMAP.md` says what comes next.

It runs games with mapper 0 (NROM), as a library and without sound. Nobody has
played one. There is no front end. The base and its license are in
`ATTRIBUTION.md`.

- **Accuracy:** all 147 tests of AccuracyCoin (commit `fa5e1346`) pass, as they
  do on the base. They use mapper 0 and NTSC only. The run is not in CI yet.
- **Processor:** all 256 instructions, interrupts, and the base's timing of each
  access.
- **Picture:** the exact version, one dot at a time, with its registers, for
  NTSC. There is no fast version.
- **Sound:** what programs can tell of it, with sample DMA and its conflicts. It
  makes no sound.
- **Controllers:** two standard ones.
- **Not started:** every other mapper, PAL and Dendy, the reset button,
  savestates, other controllers, and the shared interface for cores.
