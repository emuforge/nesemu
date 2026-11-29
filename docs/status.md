# Status

What works today, and what does not. `ROADMAP.md` says what comes next.

No game runs yet. The base and its license are in `ATTRIBUTION.md`.

- **Processor:** ported, with all 256 instructions, interrupts and the base's
  timing of each access. Its own tests pass. It has not been compared with the
  base's traces, nor run with a test program.
- **Picture:** the exact version is ported for NTSC, one dot at a time. Its own
  tests pass. It has not been compared with the base. The registers are not
  there yet, and neither is the fast version.
- **Sound, DMA, cartridges and input:** not started.
