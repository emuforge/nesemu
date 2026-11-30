# Cartridges by mapper

A header's mapper number says which board a game has, and its submapper which
version. **Every mapper that is here is on this page,** in the order of its
number. Where nothing else is said, the whole board is there.
[Where it differs from its base](differences.md) has the reasons for what is done
differently.

**Any other mapper does not start,** and the message names its number. Of the lab's
[list of releases](../../apps/nesemu-lab/README.md), five need one:

| Mapper | Releases | What it needs |
|---|---|---|
| 256 | *Ping Pong* and *Five Kids* | a console chip of its own (OneBus). Its documentation was not read yet |
| 355 | *Block Force*, and one release of *3D Block* | a second processor on the cartridge, a PIC16C54, that sees every address |
| 405 | *City Patrolman* | another console chip, the UM6578, with its own pictures, memory and DMA |

## Words used here

| Word | What it means |
|---|---|
| bank | a part of a ROM or a memory that a register puts at an address |
| program, patterns | what the processor runs, and the tiles that the picture is made of |
| counts cycles | it can interrupt after a number of the processor's cycles |
| counts lines | it can interrupt after a number of lines, which it sees by the PPU's addresses |
| bus conflict | the ROM answers a write too, so only bits that both have set arrive |
| own name tables | it starts with name tables of its own, whatever the header says. MMC2, MMC3 and its relatives, Namco 163, H3001 and FME-7 do too: side by side, or four screens if the header says so. TxSROM and mapper 158 take their own from their banks of patterns |

## Mappers 0 to 19

| Mapper | Board | Notes |
|---|---|---|
| 0 | NROM | with the memory that a header lists |
| 1 | MMC1 (B2) | ignores a write right after one that resets it. 155 is MMC1A |
| 2 | UxROM | bus conflicts with submapper 2 |
| 3 | CNROM | bus conflicts with submapper 2 |
| 4 | MMC3 (B) | counts lines. Submapper 1 is MMC6 with its 1 KiB of memory, and 3 is Acclaim's MC-ACC. Only MMC6 is revision A, which interrupts differently at 0: no header says which one a game has |
| 5 | MMC5 | with its sound, but for taking the level from reads |
| 7 | AxROM | one screen. Bus conflicts with submapper 2 |
| 9 | MMC2 | some tiles change the banks when they are drawn |
| 10 | MMC4 | as MMC2, with larger banks of program. Own name tables |
| 11 | Color Dreams | with submapper 2, bus conflicts. [Without one, none](differences.md) |
| 13 | CPROM | 16 KiB of patterns that can be written. Bus conflicts |
| 16 | Bandai FCG-1 and FCG-2 (submapper 4), LZ93D50 (5) | counts cycles. LZ93D50 can have a 256-byte serial memory. Without a submapper, both chips' registers are there. Own name tables |
| 18 | Jaleco SS88006 | counts cycles. Without speech |
| 19 | Namco 163 | counts cycles, with its sound. Name tables can be in its patterns |

## Mappers 21 to 48

| Mapper | Board | Notes |
|---|---|---|
| 21 | Konami VRC4 | counts cycles or lines, by the processor's time. Submapper 1 has no memory, and 2 has 8 KiB. Own name tables |
| 22 | Konami VRC2 | the lowest bit of a pattern bank is not connected, and there is a bit of memory at `$6000`. Own name tables |
| 23 | Konami VRC4 (submappers 1 and 2), VRC2 (any other) | VRC4 is as for 21, and submapper 2 has 2 KiB of memory. VRC2 has its bit of memory. Own name tables |
| 24, 26 | Konami VRC6 | VRC4's counter, and its sound. The two have two address lines the other way around. Own name tables |
| 25 | Konami VRC4 | as for 21. Submapper 1 has 2 KiB of memory, 2 has none, and 3 has 8 KiB. 3 is a VRC2, which is made a VRC4 as on the base. Own name tables |
| 27 | CC-21 of *Mi Hun Che* and *Super Car* | one bit of the address chooses 4 KiB of patterns, for both halves, and the one name table. Larger games with this number have another board, and do not start |
| 32 | Irem G-101 | submapper 1 has one screen. Own name tables |
| 33 | Taito TC0190FMC | own name tables |
| 34 | BNROM (submapper 2), AVE's NINA-001 (1) | BNROM has bus conflicts. A NINA-001 has its registers at the end of its memory, which is written too. Without a submapper, a game with more than 8 KiB of patterns is for a NINA-001 |
| 36 | TXC 01-22000-400 | TXC's [chip that games check](#the-chips-that-games-check) for the program, and a latch for the patterns. Three games have the board without the chip, and run here |
| 37 | ZZ | MMC3 with a register that chooses one of its three games. Own name tables |
| 38 | Bit Corp's board of *Crime Busters* | |
| 41 | Caltron 6-in-1 | one register takes its address, and not what is written. The other is there only for the last four banks of program, and has bus conflicts. Own name tables |
| 46 | Rumble Station | Color Dreams' board, with a register that chooses one of 15 games. Bus conflicts, as on the base: they are not documented |
| 47 | QJ | MMC3 with two games |
| 48 | Taito TC0190FMC with a PAL16R4 | counts lines as MMC3's revision A, with its interrupt two cycles later. Own name tables |

## Mappers 64 to 97

| Mapper | Board | Notes |
|---|---|---|
| 64 | Tengen's RAMBO-1 (800032) | counts lines as MMC3 does, or each fourth cycle, and can change between them at any time. Its interrupt is two cycles after that, and [its reload differs from MMC3's](differences.md#rambo-1). A third bank of program, and the 2 KiB banks of patterns can be 1 KiB ones. Own name tables |
| 65 | Irem H3001 | counts cycles |
| 66 | GxROM | bus conflicts |
| 67 | Sunsoft-3 | counts cycles. Own name tables |
| 68 | Sunsoft-4 | name tables can be in its patterns. Submapper 1 has a slot for a smaller cartridge, whose program is there for 1,784 reads after it was asked for. Own name tables |
| 69 | Sunsoft FME-7 and 5B | counts cycles. 5B is FME-7 with sound, and no header says which one a game has |
| 70 | made of common chips | bus conflicts. 152 is the same with one screen |
| 71 | Codemasters BF9093, or *Fire Hawk*'s BF9097 (submapper 1) | BF9097 has one screen, which a bit chooses. An old header does not say which one it is, so [a write to `$9000-$9FFF` is for BF9097's register](differences.md), and the header's name tables are there until then |
| 72 | Jaleco JF-17, JF-26 and JF-28 | bus conflicts. Without speech |
| 73 | Konami VRC3 | counts cycles |
| 74 | Waixing's 43-393 | MMC3, where banks 8 and 9 of the patterns are memory. 192 is the same with banks 8 to 11. The header's size of that memory counts, if it is NES 2.0. [Its name tables and its other memory](differences.md#mmc3-with-something-changed) are as on the base |
| 75 | Konami VRC1 | also Jaleco's JF-22. Own name tables |
| 76 | Namco 3446 | |
| 77 | Irem LROG017 | 2 KiB of patterns from a ROM, and memory for the others. Four screens. Bus conflicts |
| 78 | Jaleco JF-16, or Irem's board of *Holy Diver* (submapper 3) | bus conflicts. They choose their name tables in different ways. Own name tables |
| 79 | AVE's NINA-003, NINA-006 and MB-91 | Sachen's games have it too |
| 80 | Taito X1-005 | 128 bytes of its own memory, behind a key. Own name tables |
| 81 | NTDEC N715021, of *Super Gun* | the address has its bits |
| 82 | Taito X1-017 | as 552, with the bits of a program bank in another order. No retail game in the list has it |
| 85 | Konami VRC7 | VRC4's counter. **Without [its sound](apu.md#why-vrc7-is-silent).** Own name tables |
| 86 | Jaleco JF-13 | without speech |
| 87 | made of common chips | two bits choose the patterns, the other way around |
| 88 | Namco 3433 and 3443 | as DxROM, with 128 KiB of patterns |
| 89 | Sunsoft-2 | one screen, which a bit chooses. Bus conflicts |
| 92 | Jaleco JF-19 and JF-21 | bus conflicts. Without speech |
| 93 | Sunsoft-2 | the header's name tables. Bus conflicts |
| 94 | UN1ROM | bus conflicts |
| 95 | Namco 3425 | a bit of the pattern banks chooses name tables. Own name tables |
| 96 | Bandai's Oeka Kids | which part of a name table is read chooses the patterns. Bus conflicts. Without the tablet. Own name tables |
| 97 | Irem's board of *Kaiketsu Yanchamaru* | the first bank is the fixed one. Bus conflicts. Own name tables |

## Mappers 104 and up

| Mapper | Board | Notes |
|---|---|---|
| 104 | *Golden Five* | five of Codemasters' games. Its register for the game can lock itself. That it starts with that register held back for a time is not here |
| 112 | NTDEC's and Asder's boards | as DxROM, with other addresses. The highest bits of the pattern banks, which only a game with 512 KiB can use, are as on the base. Own name tables |
| 113 | HES | cartridges with several games. It starts with the name tables one above the other |
| 115 | Kasheng's SFC-02B, SFC-03 and SFC-004 | MMC3 with a register that can choose 16 or 32 KiB of program, and one for more patterns |
| 118 | TxSROM | MMC3, where a bit of the pattern banks chooses name tables |
| 119 | TQROM | MMC3 with 8 KiB of memory for patterns beside the ROM |
| 132 | TXC 01-22003-400, 01-22111-100 and 01-22270-000 | TXC's [chip that games check](#the-chips-that-games-check) |
| 133 | Sachen SA-72008 | only the one with 72 pins. Games for the other write to this one's register too |
| 136 | Sachen 3011 | the [JV001](#the-chips-that-games-check) |
| 137 | Sachen 8259D | 1 KiB banks for half of the patterns, and the last ones for the other half. Own name tables |
| 138, 139, 141 | Sachen 8259B, 8259C and 8259A | four banks of patterns. They differ in how large those are, and the lowest bits of a bank are the PPU's address. A cartridge with memory for patterns has no banks of it: *Q-Boy*. Own name tables |
| 140 | Jaleco JF-11, JF-12 and JF-14 | |
| 143 | Sachen TC-A01 | NROM that answers some reads with their inverted address |
| 144 | AGCI 50282 | 11 with bus conflicts, where the lowest bit is always the program's |
| 145 | Sachen SA-72007 | one bit chooses the patterns |
| 147 | Sachen 3018 | the [JV001](#the-chips-that-games-check). The cartridge with 72 pins has a latch instead, and its game runs with the chip too |
| 148 | Sachen SA-0037, and Tengen's 800008, which its *Tetris* has | 79's bits, at `$8000`. Bus conflicts |
| 150 | Sachen SA-015 and SA-630, with a chip that says 74LS374N | its eight registers can be read. The solder pad that changes a copyright text is as if the chip sees all bits. Own name tables |
| 152 | made of common chips | 70 with one screen, which a bit chooses. Own name tables |
| 153 | Bandai LZ93D50 with memory | *Famicom Jump II*: 512 KiB of program, and 8 KiB of memory that starts as `$FF` and that a register turns on. Counts cycles. Own name tables |
| 154 | Namco 3453 | one screen, which a bit chooses. Own name tables |
| 155 | MMC1A | always has its memory. A bit can take the fixed bank from the other half |
| 156 | Daou DIS23C01 | a bank for each 1 KiB of patterns. One screen until its register for the name tables is written. Own name tables |
| 157 | Bandai Datach | a serial memory of its own, and another on a cartridge that lists one. Counts cycles. **There is no barcode reader.** Its own memory is saved with each game, and games do not share it. Own name tables |
| 158 | Tengen's RAMBO-1 (800037) | 64, where the highest bit of each of the pattern banks that are seen first chooses a name table. *Alien Syndrome* |
| 159 | Bandai LZ93D50 | counts cycles, with a 128-byte serial memory when the header lists it. Own name tables |
| 163 | Nanjing FC-001 | with a bit set, each half of a name table has its own 4 KiB of patterns. Two bits of what is written can change places, and one bit can be read back. **Submapper 1,** with a speech chip, does not start |
| 164 | Yancheng cy2000-3 | a 93C66 serial memory with 512 bytes keeps the save, and is the only memory here. **Its mode with one bit for each dot is not here.** *Yingtao Xiao Wanzi*, the only game in the list, did not use it in 90 seconds. Own name tables |
| 172 | Super Mega P-4070 | the [JV001](#the-chips-that-games-check) with its pins the other way around. Whether it inverts chooses the name tables. Own name tables |
| 173 | Idea-Tek's board | TXC's [chip that games check](#the-chips-that-games-check). Whether it inverts chooses the patterns |
| 176 | 8025 | [MMC3 for large cartridges](#176) |
| 177 | Hengge Dianzi | as 241, with a bit for the name tables and banks of memory. Without speech. Own name tables. **Submapper 1,** with more memory for patterns, does not start |
| 178 | Waixing FS305 and others | four ways to have banks of program, and banks of memory. Submapper 1's sensor never sees anything, and what its bit then is, is not known. **Submappers 2 and 3,** with a speech chip and with solder pads, do not start. Own name tables |
| 180 | UNROM M5 | the second bank changes, not the first. No bus conflicts |
| 184 | Sunsoft-1 | |
| 185 | CNROM with protection | submappers 4 to 7 say which value shows the patterns, and `$FF` is read while they are off. **A file without one of these does not start.** Bus conflicts |
| 188 | Bandai's Karaoke Studio | a cartridge with more songs is the second half of a file. Its microphone register is there, with nothing held and no sound. Bus conflicts |
| 189 | TXC's 01-22017-000 and 01-22018-400 | MMC3, where all 32 KiB of program change by a register at `$4120-$7FFF` |
| 190 | Zemina's board of *Magic Kid Googoo* | the fixed bank is the first one |
| 192 | Waixing's FS308 | as 74, with 4 KiB of memory for patterns |
| 193 | NTDEC TC-112 | its registers are from `$6000` on. No game in the list wrote the one for the name tables in 90 seconds |
| 206 | DxROM (Namco 108) | MMC3's banks, without its counter |
| 207 | Taito X1-005 | 80, where each half of the screen has its own name table. Own name tables |
| 208 | Gouder 37017 | MMC3, where all 32 KiB of program change, and the same register chooses the name tables. The game runs four bytes that were written through a table. Submapper 1 has no registers of its own |
| 210 | Namco 340, or Namco 175 (submapper 1) | a 175 has 2 KiB of memory that can be turned off, and its own name tables. A 340 chooses its own |
| 212 | cartridges with many games | the address has its bits. The solder pads that choose a menu are all 0. Own name tables |
| 216 | RCM GS-2015, of *Magic Jewelry II* | the address has its bits |
| 224 | KT-008 | it has [268's chip](#268), as submapper 1 |
| 227 | cartridges with many games, and games with a battery | the address has its bits. Games with a battery do not have the modes that are like UNROM's. Own name tables. Without solder pads and protected memory for patterns. **Submappers 1 and 2,** which have those, do not start |
| 228 | *Action 52* and *Cheetahmen II* | the address has nearly all of its bits. Own name tables |
| 232 | Codemasters BF9096 | games of four in one. Two bits choose which 64 KiB they have. Submapper 1 has those bits the other way around |
| 234 | D-1012 of the *Maxi 15* cartridges | **what the program reads at a register is what the register gets.** A bit chooses ROMs 3 and 4. The one that turns them off is not here. Own name tables |
| 240 | C&E's boards of *Jing Ke Xin Zhuan* and *Sheng Huo Lie Zhuan* | the register is at all of `$4020-$5FFF`, as no header says which board it is |
| 241 | BNROM with memory | no bus conflicts. Without speech |
| 242 | as 227 | with up to 512 KiB of program. A cartridge with a second ROM, and so more of it, does not start. Own name tables |
| 244 | C&E's board of *Decathlon* | as on the base: it is not documented |
| 246 | C&E G0151-1, of *Fengshenbang* | 2 KiB of memory at `$6800-$6FFF`. Reads of the vectors, and of some bytes before them, have a bit of the bank set |
| 249 | Waixing's, with a T9552 | MMC3, where a register puts the address lines in another order |
| 250 | Nitra | MMC3, where the address has what is written |
| 258 | 158B | MMC3 with a register that can choose the program, and eight values to read |
| 262 | Sachen's board of *Street Heroes* | MMC3 with one more bit for each 2 KiB of patterns, or 8 KiB of memory for them. Its jumper is set to the name in English |
| 268 | AA6023 (SMD132 and SMD133) | [MMC3 for large cartridges](#268) |
| 290 | NTD-03 of *Asder 20-in-1* | the address has all of its bits. Own name tables. [Not in the base](differences.md#boards-that-the-base-does-not-have) |
| 299 | TXC's MGC-023, a 4-in-1 or 6-in-1 | own name tables. Not in the base |
| 334 | the board of *5-in-1* (1993) | MMC3 without its program banks: one register, which is there when memory would be, chooses 32 KiB. Its jumper is set to the menu without repeated games |
| 533 | Sachen 3014 | what was written last is read in four bits of `$E000-$EFFF`. Bus conflicts in writes. Not in the base |
| 553 | Sachen 3013 | NROM with 16 KiB of program, and `$3A` in all of `$8000-$BFFF`. Not in the base |
| 558 | YC-03-09 | 32 KiB of program at a time. A header with 512 bytes of memory has them in a 93C66, and others have memory at `$6000`. Not in the base |

## 176

**The 8025,** with registers at `$5000-$5FFF` that choose where MMC3's banks are, or
choose them without it ([its documentation](https://www.nesdev.org/wiki/INES_Mapper_176)).

- **The submapper says which version it is.** 28 of the 30 releases in the list have
  2, and the others 0. In 2, a bit of `$A001` turns on 32 KiB of memory, one name table for the
  whole screen, and 8 KiB of memory in the place of the first patterns. Memory can
  then also be where the registers are. The page says that later games use that
  register to protect themselves from being copied.
- **An old header names no version.** As on the base, the size of the program then
  decides: 1 for more than 128 KiB and less than 2 MiB, and otherwise 0. The base
  has another board for 128 KiB, which has two of these registers.
- The registers answer at `$5010` and at every address with that bit. Other boards
  need other bits, and the page says that this one works with every file.
- **In submapper 2, `$46` and `$47` are "swapped" in the page's table.** It does not
  say what that means, so nothing is.

## 268

**The AA6023,** also in 224, with registers beside or over the memory
([its documentation](https://www.nesdev.org/wiki/NES_2.0_Mapper_268)). The base does
not have it.

- Submappers 0 to 5, 10 and 11 are here. The games that ran have 0 and 1. **Submappers
  6 to 9 do not start.**
- It interrupts as MMC3's revision A does.
- A bit can lock its registers, so that a game can use its memory over them.
- The "weird" modes, the one like UNROM and memory at `$5000` are not here. The page
  knows no game for the first.

## 512 and 516

| Mapper | Board | Notes |
|---|---|---|
| 512 | Sachen's board of *Zhongguo Daheng* | MMC3 with 8 KiB of memory for patterns, and four name tables besides the console's two. Its other memory is always on |
| 516 | the board of *Cocoma Pack* | MMC3 in 128 KiB of each ROM, which some addresses choose |

## The chips that games check

**Six mappers have a chip that can count and invert what it gets: 36, 132, 136, 147,
172 and 173.** A game writes a value, has it copied, counted or inverted, and reads it
back. When that is not what it should be, the game does not go on, or shows wrong
patterns. A write to `$8000-$FFFF` then puts the value on the pins that choose banks,
whatever is written.

| Chip | What it has | Mappers |
|---|---|---|
| TXC 05-00002-010 | three bits, and one more that only comes back, inverted or not | 36, 132, 173 |
| JV001 | four bits, and two more that are copied, and come back inverted or not | 136, 147, 172 |

What differs from board to board is which bits of the bus are on its pins, and what
its pins choose. It is as in [the documentation](differences.md), and not as on the
base.

## 521

**Dreamtech's board of *Korean Igo*.** Its fixed bank, the last one, is a ROM of its
own, so a file can have 144 KiB of program. A register at `$5020` chooses the other
bank.

## 547

**Konami's QTa adapter,** for the *Space School* and *Space College* cartridges. The
base does not have it, so it is written from
[its documentation](https://www.nesdev.org/wiki/NES_2.0_Mapper_547) and checked
with its games.

- **A file has the adapter in it.** Its program, 128 KiB, comes first, and then the
  game's 512 KiB. The patterns are the adapter's 128 KiB of kanji. No other file is
  needed.
- **Its VRC5 chip has a second memory beside the name tables.** For each tile of
  the background it has the bank that the patterns come from: 8 KiB of memory, or
  the kanji. Sprites have their own bank.
- **It finds characters.** A game writes a code of JIS X 0208 and one of four parts of
  its picture. It reads back the tile and the bank that it then writes to both
  memories. The ROM has one bit for each dot, and the chip adds the other one.
- It counts cycles. It has 8 KiB of memory, and the game has 8 KiB more, which its
  battery keeps.

[What is not known, and how its characters were checked](differences.md#qtas-characters)
is with the differences.

## 552

**Taito's X1-017,** with the bits of a program bank in the order that the chip has
them. The base does not run its games. It has 5 KiB of memory in three parts. Each is
there only after its key, `$CA`, `$69` or `$84`, was written, and 0 is read where
nothing is there. No game uses its counter, which is not here.

All four of its games show their menus or more. *Kyuukyoku Harikiri Koushien*
makes its save when it is first run, and then shows only a message until it is
turned off and on. With the save, it goes on to its menus.
