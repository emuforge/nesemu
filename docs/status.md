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

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

| | Missing |
|---|---|
| 1. The interface | all of it: it comes with this core |
| 2. One binary | halfdot is only a Rust library |
| 3. Stands alone, steps aside | there is no mode yet |
| 4. Button mapping | there is none: the console's buttons are passed in as they are |
| 5. The base and settings | most of the base (`docs/features.md`), and there is no list of settings |
| 6. What the player has | no savestates or battery saves |
| 8. Pure and lean | it contains no extras, but its speed has not been measured, and there is no standard or command for it |
| 9. Proof | no lab or public record, and the accuracy run is not in CI |

Commandments 7 and 10 are followed so far, and have to stay so.
