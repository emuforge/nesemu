# Cartridges by mapper

A header's mapper number says which board a game has, and its submapper which
version. **Every mapper that is here is on this page,** in the order of its
number. Where nothing else is said, the whole board is there.
[Where it differs from its base](differences.md) has the reasons for what is done
differently.

**Any other mapper does not start,** and the message names its number. The lab's
[list of releases](../../apps/nesemu-lab/README.md) has none of those.

## Words used here

| Word | What it means |
|---|---|
| bank | a part of a ROM or a memory that a register puts at an address |
| program, patterns | what the processor runs, and the tiles that the picture is made of |
| counts cycles | it can interrupt after a number of the processor's cycles |
| counts lines | it can interrupt after a number of lines, which it sees by the PPU's addresses |
| bus conflict | the ROM answers a write too, so only bits that both have set arrive |
| own name tables | it starts with name tables of its own, whatever the header says. MMC2, MMC3 and its relatives, Namco 163, H3001 and FME-7 do too: side by side, or four screens if the header says so. TxSROM takes its own from its banks of patterns |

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
| 32 | Irem G-101 | submapper 1 has one screen. Own name tables |
| 33 | Taito TC0190FMC | own name tables |
| 34 | BNROM | bus conflicts. **Games with patterns in a ROM have another board, which is not here** |
| 37 | ZZ | MMC3 with a register that chooses one of its three games. Own name tables |
| 47 | QJ | MMC3 with two games |
| 48 | Taito TC0190FMC with a PAL16R4 | counts lines as MMC3's revision A, with its interrupt two cycles later. Own name tables |

## Mappers 65 to 97

| Mapper | Board | Notes |
|---|---|---|
| 65 | Irem H3001 | counts cycles |
| 66 | GxROM | bus conflicts |
| 67 | Sunsoft-3 | counts cycles. Own name tables |
| 68 | Sunsoft-4 | name tables can be in its patterns. Submapper 1 has a slot for a smaller cartridge, whose program is there for 1,784 reads after it was asked for. Own name tables |
| 69 | Sunsoft FME-7 and 5B | counts cycles. 5B is FME-7 with sound, and no header says which one a game has |
| 70 | made of common chips | bus conflicts. 152 is the same with one screen |
| 72 | Jaleco JF-17, JF-26 and JF-28 | bus conflicts. Without speech |
| 73 | Konami VRC3 | counts cycles |
| 75 | Konami VRC1 | also Jaleco's JF-22. Own name tables |
| 76 | Namco 3446 | |
| 77 | Irem LROG017 | 2 KiB of patterns from a ROM, and memory for the others. Four screens. Bus conflicts |
| 78 | Jaleco JF-16, or Irem's board of *Holy Diver* (submapper 3) | bus conflicts. They choose their name tables in different ways. Own name tables |
| 80 | Taito X1-005 | 128 bytes of its own memory, behind a key. Own name tables |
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

## Mappers 118 to 210

| Mapper | Board | Notes |
|---|---|---|
| 118 | TxSROM | MMC3, where a bit of the pattern banks chooses name tables |
| 119 | TQROM | MMC3 with 8 KiB of memory for patterns beside the ROM |
| 140 | Jaleco JF-11, JF-12 and JF-14 | |
| 152 | made of common chips | 70 with one screen, which a bit chooses. Own name tables |
| 153 | Bandai LZ93D50 with memory | *Famicom Jump II*: 512 KiB of program, and 8 KiB of memory that starts as `$FF` and that a register turns on. Counts cycles. Own name tables |
| 154 | Namco 3453 | one screen, which a bit chooses. Own name tables |
| 155 | MMC1A | always has its memory. A bit can take the fixed bank from the other half |
| 157 | Bandai Datach | a serial memory of its own, and another on a cartridge that lists one. Counts cycles. **There is no barcode reader.** Its own memory is saved with each game, and games do not share it. Own name tables |
| 159 | Bandai LZ93D50 | counts cycles, with a 128-byte serial memory when the header lists it. Own name tables |
| 180 | UNROM M5 | the second bank changes, not the first. No bus conflicts |
| 184 | Sunsoft-1 | |
| 185 | CNROM with protection | submappers 4 to 7 say which value shows the patterns, and `$FF` is read while they are off. **A file without one of these does not start.** Bus conflicts |
| 188 | Bandai's Karaoke Studio | a cartridge with more songs is the second half of a file. Its microphone register is there, with nothing held and no sound. Bus conflicts |
| 206 | DxROM (Namco 108) | MMC3's banks, without its counter |
| 207 | Taito X1-005 | 80, where each half of the screen has its own name table. Own name tables |
| 210 | Namco 340, or Namco 175 (submapper 1) | a 175 has 2 KiB of memory that can be turned off, and its own name tables. A 340 chooses its own |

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
