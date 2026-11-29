# Status

What works today, and what does not. `ROADMAP.md` says what comes next.

It runs NTSC games with mappers 0, 1, 2, 3, 4 and 7, with sound, as a library and
in a standalone app. The base and its license are in `ATTRIBUTION.md`.

- **Accuracy:** all 147 tests of AccuracyCoin (commit `fa5e1346`) pass, as they
  do on the base. They use mapper 0 and NTSC only. The run is not in CI yet.
- **Processor:** all 256 instructions, interrupts, and the base's timing of each
  access.
- **Picture:** the exact version, one dot at a time, with its registers, for
  NTSC. There is no fast version. The colours are those of the base's standard
  decoder.
- **Sound:** all five channels, at 48 kHz. No cartridge's own sound chip.
- **Cartridges:** NROM, MMC1, UxROM, CNROM, MMC3 and AxROM. A game with MMC6 or
  MC-ACC, which are variants of MMC3, is refused with a message. Bus conflicts
  are not emulated. MMC3's interrupts can differ from the base's for single
  frames, for a reason that is not known yet.
- **Controllers:** two standard ones. There is no light gun, Power Pad or
  adapter for four players, so games that need one cannot be played.
- **The app:** a `.nes` file or a `.zip` with one, a window and fullscreen, sound,
  gamepads and the keyboard, pause, fast forward and screenshots. `controls.txt`
  changes the controls. The battery's saves are kept on disk. **Savestates are
  only in memory, and are lost when the app is closed.** There is no menu, rewind
  or frame rate display. It was only run on Linux with Wayland.
- **Not started:** every other mapper, PAL and Dendy, the reset button, and the
  shared interface for cores.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

| | Missing |
|---|---|
| 1. The interface | all of it: it comes with this core |
| 2. One binary | there is only a standalone app, and the wrapping is not there yet |
| 3. Stands alone, steps aside | the app has no menu, and is the only mode |
| 4. Button mapping | the app has a `controls.txt` of its own, for all games and gamepads alike. There is no shared mapping or menu for it |
| 5. The base and settings | most of the base (`docs/features.md`), and there is no list of settings |
| 6. What the player has | savestates are only in memory, and have no format |
| 8. Pure and lean | it contains no extras, but its speed has not been measured, and there is no standard or command for it |
| 9. Proof | no lab or public record, and the accuracy run is not in CI |

Commandments 7 and 10 are followed so far, and have to stay so.
