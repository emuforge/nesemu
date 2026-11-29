# Status

What works today, and what does not. `ROADMAP.md` says what comes next.

It runs NTSC and PAL games with mappers 0, 1, 2, 3, 4, 5, 7, 9, 10, 13, 16, 18,
19, 21, 22, 23, 24, 25, 26, 32, 33, 34 (BNROM only), 37, 47, 48, 65, 66, 67, 68, 69, 70, 72,
73, 75, 76, 77, 78, 80, 82, 85, 86, 87, 88, 89, 92, 93, 94, 95, 96, 97, 118, 119,
140, 152, 153, 154, 155, 157, 159, 180, 184, 185 (when the header has its
submapper), 188, 206, 207, 210, 547 and 552, with sound, as a library and in a
standalone app. The base and its license are in `ATTRIBUTION.md`.

- **Accuracy:** all 147 tests of AccuracyCoin (commit `fa5e1346`) pass, as they
  do on the base. They use mapper 0 and NTSC only. The run is not in CI yet.
- **Regions:** NTSC and PAL, each with its own clock, lines, interrupts and sound.
  The header chooses: PAL when an NES 2.0 header says that the game is for PAL
  alone, and NTSC otherwise, so a PAL game with an old header runs as NTSC. No
  setting changes it yet. Each kind of board has code of its own for PAL. A
  savestate from one kind of console is refused by the other.
- **Processor:** all 256 instructions, interrupts, and the base's timing of each
  access.
- **Picture:** the exact version, one dot at a time, with its registers. There is
  no fast version. The colours are those of the base's standard
  decoder.
- **Sound:** all five channels, at 48 kHz, and the sound of Namco 163 and VRC6.
  Their volumes beside them are those of the base's core. No other cartridge's
  sound chip: VRC7's, MMC5's and 5B's are silent.
- **Cartridges:** NROM (with memory on the cartridge when the header lists it), MMC1, MMC2, MMC5 (without its sound, which a console for
  the US does not play), UxROM, CNROM, CPROM, AxROM, BNROM, GxROM,
  DxROM, SS88006 (without its speech), Namco 163 and FME-7 (without a 5B's sound), and MMC3 with its variants MC-ACC, MMC6, TxSROM, TQROM and QJ. MMC6 is
  the only MMC3 with revision A, as a header does not name it. BNROM, CPROM
  and GxROM have bus conflicts. So do UxROM, CNROM and AxROM, when the header says
  so (submapper 2). The board, and how the name tables are arranged, are what the
  header says, even when it is wrong.
- **More cartridges,** mostly Japanese: MMC4, ZZ (three games in one), G-101,
  TC0190FMC with and without its counter of lines, VRC1 to VRC4, X1-005 with its
  memory, H3001, Sunsoft-3, Sunsoft-4 with the smaller cartridges that plug into
  one, Namco's 175 and 340,
  its 3425, 3433, 3443, 3446 and 3453, Irem's LROG017 and those of Holy Diver
  and Kaiketsu Yanchamaru, Jaleco's JF-11, JF-13, JF-14, JF-16, JF-17 and JF-19,
  Sunsoft-1 and Sunsoft-2, UN1ROM, UNROM M5, CNROM with protection, and others
  made of common chips. These start with the name tables that the base starts
  them with, whatever the header says. The Jaleco boards that speak are silent.
- **Bandai's, and others with more than banks:** FCG-1, FCG-2 and LZ93D50 with
  their serial memories, Datach without its barcode reader, *Famicom Jump II*'s
  board, Oeka Kids without its tablet, Karaoke Studio without its microphone,
  VRC6, VRC7 without its sound, MMC1A and X1-017 without its counter, which no
  game uses. Datach's own memory is saved with each game, and games do not
  share it as they do on the console.
- **Where it differs from the base,** as the hardware's documentation says:
  - FCG-1 and FCG-2 have their registers only at `$6000-$7FFF`, write their
    counter itself and have no serial memory. LZ93D50 has its registers only from
    `$8000` on. [(16)](https://www.nesdev.org/wiki/INES_Mapper_016)
  - Both serial memories take the highest bit first, and can read and write
    several bytes in a row. [(159)](https://www.nesdev.org/wiki/INES_Mapper_159)
  - *Famicom Jump II*'s memory is there when a register turns it on.
    [(153)](https://www.nesdev.org/wiki/INES_Mapper_153)
  - Oeka Kids has two name tables side by side.
    [(96)](https://www.nesdev.org/wiki/INES_Mapper_096) Karaoke Studio has a bit
    for its name tables and bus conflicts. With nothing plugged in, it reads what
    is on the bus. [(188)](https://www.nesdev.org/wiki/INES_Mapper_188)
  - MMC1A can have its fixed bank from either half.
    [(155)](https://www.nesdev.org/wiki/MMC1)
  - X1-017's memory needs its three keys, and mapper 552 is there.
    [(82 and 552)](https://www.nesdev.org/wiki/Taito_X1-017) *Kyuukyoku Harikiri
    Koushien* shows only a message until it is turned off and on, as it makes its
    save then.
  - Konami's QTa adapter (547) is there. The games' own text shows that its kanji
    are found with `$20` taken from their codes, where the page has `$21`. For a
    code that is no character, what the chip does is not known: the nine boxes for
    a student's number show a wrong one. So are its first values, what `$2007`
    reads from its second memory, and how that memory is arranged.
    [(547)](https://www.nesdev.org/wiki/NES_2.0_Mapper_547)
  - Mapper 207's two large pattern banks each choose the name tables of their own
    half of the screen. [(207)](https://www.nesdev.org/wiki/INES_Mapper_207)
  - Protected CNROMs use the header's submapper, so four more of them start.
    [(185)](https://www.nesdev.org/wiki/INES_Mapper_185)

  The games that have these boards were compared with the base too. Only the
  Oeka Kids and Karaoke Studio games differ in memory: their devices are not here.
  That may not be the only reason. Those of mappers 547 and 552 do not start on the base.
- **Controllers:** two or four standard ones, a light gun, a Power Pad or a
  paddle: what an NES 2.0 header says, or what the menu says. The mouse is the
  light gun and the paddle, and the keyboard has the Power Pad. There is no Power
  Glove or Miracle Piano, so their games have two standard controllers.
- **The app:** a `.nes` file or a `.zip` with one. The window, sound, files, log,
  savestate slots and
  [basics](https://github.com/emuforge/harness/blob/main/guides/frontends.md#the-basics)
  are forge's (`forge-app`), and so is the menu (`forge-menu`). They have xbemu's
  keys, double click, messages, looks, options and screenshots. There is also fast
  forward (Tab). VSync is off by default, as the game keeps its own time. There is
  no rewind. It was run on Linux, with Wayland and with X11. Gamepads were not
  tried in the menu.
- **Savestates:** ten slots on disk for each game, with pictures, and `--state`.
  They have everything but the cartridge's programs and patterns, in sections that have
  versions (`forge-state`). A state of another game, or a damaged one, is
  refused. **A state has the battery's memory too,** as games also work with it.
  When that differs from the save, the save is first copied beside itself
  (`saves/<id>.before-state-<n>.sav`, the last ten). `examples/states.rs` checks
  them on a person's games.
- **The reset button** is in the core (`Nes::reset`), and memory stays. The app's
  `Reset game` turns the console off and on.
- **Not started:** every other mapper, Dendy, and the shared interface for
  cores.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

| | Missing |
|---|---|
| 1. The interface | all of it: it comes with this core |
| 2. One binary | there is only a standalone app, and the wrapping is not there yet |
| 3. Stands alone, steps aside | the app is the only mode |
| 4. Button mapping | the menu can change every button, but the mapping is the app's own (`controls.txt`), and is the same for all games, gamepads and players |
| 5. The base and settings | parts of the base (`docs/features.md`). The list of settings is the app's, and no front end can read it |
| 8. Pure and lean | it contains no extras. There is no speed standard, and no command that measures it. There is no fast picture code |
| 9. Proof | the lab (`apps/nesemu-lab`) has no movies and no live sessions, and the accuracy run is not in CI |

Commandments 6, 7 and 10 are followed so far, and have to stay so.
