# Attribution

nesemu is a port, and so a derived work, of the project below. Its authors did the
research that this emulator rests on. They have no part in nesemu: please report
its problems here, and not to them.

## The base

- **Project:** Nestopia, as Nestopia JG, taken from its libretro port:
  <https://github.com/libretro/nestopia>. Its README names Nestopia JG
  (<https://gitlab.com/jgemu/nestopia>) as the upstream.
- **Authors:** Martin Freij (2003-2008), the Nestopia UE contributors
  (2008-2018) and Rupert Carmichael (2020-2026), as its README names them. Single
  files name more authors. They are added here with what is ported from them.
- **License:** GPL-2.0-or-later, so it can be part of a GPL-3.0-or-later work.
  Read on 2026-11-28: the README ("GPL-2.0-or-later"), the header of
  `source/core/NstPpu.cpp` ("either version 2 of the License, or (at your
  option) any later version"), and a search of the start of each of the 623
  source files in `source/core`, which all have license text. The libretro
  front end (`libretro/`) and `nes_ntsc` (LGPL-2.1-or-later) are not ported.
- **Commit:** `349bc90ce4963b73120104590b3d6d893c9df8ce` (2026-11-27)
- **What is ported:**
  - the processor (`crates/nesemu-core/src/cpu.rs`), from
    `source/core/NstCpu.cpp` and `NstCpu.hpp`;
  - the picture, for NTSC, PAL and Dendy (`crates/nesemu-core/src/ppu.rs`, and its registers
    in `console.rs`), from `source/core/NstPpu.cpp` and `NstPpu.hpp`;
  - the sound unit, for NTSC, PAL and Dendy (`crates/nesemu-core/src/apu.rs`, `sound.rs` and
    `console.rs`), from `source/core/NstApu.cpp` and `NstApu.hpp`;
  - the boards of the mappers that `docs/status.md` lists (`crates/nesemu-core/src/boards.rs` and `boards/`),
    from `NstBoardMmc1`, `NstBoardUxRom`, `NstBoardCxRom`, `NstBoardMmc3`,
    `NstBoardAcclaimMcAcc`, `NstBoardTxRom`, `NstBoardGxRom`,
    `NstBoardNamcot34xx`, `NstBoardMmc2`, `NstBoardMmc5`, `NstBoardMmc6`, `NstBoardBxRom`,
    `NstBoardQj`, `NstBoardJalecoSs88006`, `NstBoardNamcot163`,
    `NstBoardSunsoftFme7`, `NstBoardSunsoft5b`, `NstBoardAxRom`, `NstBoardMmc4`, `NstBoardZz`,
    `NstBoardDiscrete`, `NstBoardIremG101`, `NstBoardIremHolyDiver`,
    `NstBoardIremKaiketsu`, `NstBoardIremLrog017`, `NstBoardJalecoJf11`,
    `NstBoardJalecoJf13`, `NstBoardJalecoJf16`, `NstBoardJalecoJf17`,
    `NstBoardJalecoJf19`, `NstBoardKonamiVrc1`, `NstBoardNihon`,
    `NstBoardSunsoft1`, `NstBoardSunsoft2`, `NstBoardTaitoTc0190fmc`,
    `NstBoardTaitoTc0190fmcPal16r4`, `NstBoardTaitoX1005`,
    `NstBoardKonamiVrc2`, `NstBoardKonamiVrc3`, `NstBoardKonamiVrc4`,
    `NstBoardIremH3001`, `NstBoardSunsoft3`, `NstBoardSunsoft4`,
    `NstBoardSunsoftDcs`, `NstBoardNamcot175`, `NstBoardNamcot340`,
    `NstBoardBandaiLz93d50`, `NstBoardBandaiLz93d50ex`, `NstBoardBandai24c0x`,
    `NstBoardBandaiDatach`, `NstBoardBandaiOekaKids`,
    `NstBoardBandaiKaraokeStudio`, `NstBoardKonamiVrc6`, `NstBoardKonamiVrc7`
    (without its sound), `NstBoardTaitoX1017`, `NstBoardTengen`,
    `NstBoardTengenRambo1`, `NstBoardCamerica`, `NstBoardAgci`,
    `NstBoardAveNina`, `NstBoardHes`, `NstBoardSachenSa0037`, `NstBoardSachenSa72008`,
    `NstBoardCaltron`, `NstBoardRumbleStation`, `NstBoardAe`, `NstBoardAveD1012`,
    `NstBoardBmcFk23c`, `NstBoardBmcSuper24in1`, `NstBoardGouder`, `NstBoardKasing`,
    `NstBoardNitra`, `NstBoardSachenDaheng`, `NstBoardSachenStreetHeroes`,
    `NstBoardTxcTw`, `NstBoardUnl158b`, `NstBoardUnlXzy`, `NstBoardWaixing`,
    `NstBoardWaixingSecurity`,
    `NstBoardSachenS8259`, `NstBoardSachen74x374`, `NstBoardSachenTca01`,
    `NstBoardSachenTcu`, `NstBoardSachenSa72007`, `NstBoardTxc`,
    `NstBoardTxcPoliceman`, `NstBoardTxcMxmdhtwo`, `NstBoardNtdec`,
    `NstBoardUnlCc21`, `NstBoardOpenCorp`, `NstBoardMagicKidGoogoo`,
    `NstBoardDreamtech`, `NstBoardNanjing`, `NstBoardWaixingFfv`,
    `NstBoardWaixingSgzlz`, `NstBoardWaixingZs`, `NstBoardHenggedianzi`,
    `NstBoardBmc1200in1`, `NstBoardBmcSuperHiK300in1`, `NstBoardRcm`,
    `NstBoardCneShlz`, `NstBoardCneDecathlon` and `NstBoardCnePsb` in
    `source/core/board`, and
    `source/core/NstTimer.hpp`;
  - the palettes of the extra (`extras/palettes`): the colour decoder and its five sets of axes,
    the RGB PPU's palette and how a palette of 64 colours gets its tints, from
    `source/core/NstVideoRenderer.cpp` and `source/core/api/NstApiVideo.cpp`, and the eleven
    palettes of 64 colours in the libretro port's `libretro/palettes.hpp`, named as its
    `libretro/libretro_core_options.h` names them. Who made those is below;
  - what players use (`crates/nesemu-core/src/input.rs`), from `NstInpAdapter`,
    `NstInpFamilyKeyboard` (without its data recorder), `NstInpPad`, `NstInpPaddle`,
    `NstInpPowerPad` and `NstInpZapper` in
    `source/core/input`, and `source/core/NstCartridgeInes.cpp`;
  - that two games in `crates/nesemu-core/src/four_players.rs` are for four players, from
    `NstDatabase.xml`;
  - frames and reads of nothing (`crates/nesemu-core/src/console.rs`), from
    `source/core/NstMachine.cpp` and `source/core/board/NstBoard.cpp`;
  - the Famicom Disk System RAM Adapter registers, drive timing and wavetable expansion sound
    (`crates/nesemu-core/src/fds/mod.rs`, `disk.rs` and `audio.rs`), from
    `source/core/NstFds.cpp` and `NstFds.hpp` (excluding any BIOS ROM).

Its license is in `licenses/nestopia-COPYING`.

## Clean-room FDS BIOS

`crates/nesemu-core/src/fds/bios.rs` is written from scratch in Rust source from the public
[NESdev Wiki *FDS BIOS*](https://www.nesdev.org/wiki/FDS_BIOS) specification and refined by
boundary watching (`docs/hw/fds-bios.md`). Its 8×8 1BPP font at `$E000–$E13F` is original. No
bytes or code from Nintendo's FDS BIOS ROM or any disassembly are used.

## VRC7 expansion sound

- **`forge-ym2413`**, emuforge's clean-room YM2413 (OPLL) core in
  <https://github.com/emuforge/forge>, MPL-2.0.
- **`forge-opll-patches`**, MPL-2.0 AND MIT, containing Mitsutaka Okazaki's clean-room guessed
  YM2413 instrument estimates ported from [emu2413](https://github.com/digital-sound-antiques/emu2413)
  (MIT, `Copyright (c) 2001-2019 Mitsutaka Okazaki`). No VRC7 instrument ROM dump is used.

## The palettes of the extra

`extras/palettes` has the palettes that its base has (above), and credits who made them:

- **Royaltea:** made from an unmodified AV Famicom on a Sony PVM-2530 with RCA cables and
  every setting at its default, as the commit that added it to the base says (Rupert
  Carmichael, 2024-02-18, `8707e779`).
- **The FBX palettes** (Digital Prime, Magnum, Smooth V2, Composite Direct, PVM-style D93,
  NTSC hardware and NES Classic, fixed): by **FirebrandX**
  (<https://www.firebrandx.com/nespalette.html>), as the base has them (`f3ec2e40`, 2025-11-08).
- **The Wii Virtual Console's palettes,** as it was and restored: by **SuperrSonic**, added to the
  base by the Wii VC Project (`d2eefab2`, 2025-04-24).
- **PAL, the RGB PPU's palette, and the decoders** (Canonical, Consumer, Alternative and the Sony
  CXA2025AS, US and JP): the base's own.

## nesemu's own colours

`crates/nesemu-core/src/palette.rs` is nesemu's own, and no table of colours is copied. It
computes each colour from the voltages and phases on the NESdev Wiki's page
[NTSC video](https://www.nesdev.org/wiki/NTSC_video) (lidnariq's measurements of a console, and
the decoding formulas of SMPTE 170M that it gives). Its one strength of colour is fitted to
**FirebrandX's "Composite Direct (FBX)"**, which they describe as an unmodified capture of a
front-loader NES's composite output (<https://www.firebrandx.com/nespalette.html>), used as a
measurement.

## Hardware documentation

Where boards differ from the base, they rest on facts from the
[NESdev Wiki](https://www.nesdev.org/wiki/). `docs/hw/differences.md` links to them.
No code or text is from it.

## In the app

- **forge,** emuforge's shared parts, with xbemu's menu and savestates:
  <https://github.com/emuforge/forge>, MPL-2.0. The menu's font is from
  `font8x8` by Daniel Hepper, in the public domain.
- **The `pulseaudio` crate** by Colin Marc, MIT, makes and reads the messages for
  PulseAudio and PipeWire, in forge's sound on Linux:
  <https://github.com/colinmarc/pulseaudio-rs>.
- **The gamepad mappings** that `gilrs` has are from the SDL game controller
  database.
- This software is based in part on the work of the Independent JPEG Group
  (through the `jpeg-encoder` crate, which writes screenshots).

The other Rust crates are in `Cargo.lock`, and keep their own licenses.
`deny.toml` has the licenses that are allowed. All of them go together with the
GPL.

## Others

Used to test, and not part of nesemu:

- **No-Intro:** <https://no-intro.org>. The names of the releases in the lab's
  list (`apps/nesemu-lab/games.tsv`) are as in its sets. The hashes are of a
  person's own files. Nothing else of it is used.
- **AccuracyCoin**, by Chris Siebert, MIT:
  <https://github.com/100thCoin/AccuracyCoin>, commit
  `fa5e13463e497626cc3c460662f9d56a08d75603`. An accuracy test program.
- **The toolAssisted.run archive:**
  <https://github.com/ToolAssisted-run/archive>, commit
  `318e8baffb9cab9342017f27530894b75dee1be9`. Movies, CC BY 4.0, and CC BY 2.0
  for those marked as imported. Each run's record names its authors. They are
  credited wherever a movie's result is shown. No movie is copied here.
