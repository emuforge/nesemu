# Game files and headers

A cartridge game is a `.nes` file: a header of 16 bytes, 512 bytes of a trainer if there is
one, the program, and then the patterns. A trainer is skipped and not used. Famicom Disk
System games are `.fds` (with or without a 16-byte `FDS\x1a` header) or `.qd` disk images
([Famicom Disk System](fds.md)). The app and the lab also open a `.zip` with one game in it.
Headerless cartridge files and UNIF files cannot be opened.

## What is read from the header

| What | Old format (iNES) | NES 2.0 |
|---|---|---|
| Size of the program and the patterns | yes | yes, up to the larger ones, and as a power of two |
| Mapper | 0 to 255 | 0 to 4095 |
| Submapper | none | yes |
| Name tables, a battery, four screens | yes | yes |
| Size of the memory | guessed, as below | yes |
| NTSC, PAL or Dendy | not used | yes |
| What is plugged in | none | yes |

**What the old format does not say is guessed:**

- Memory is 8 KiB, unless byte 8 says more. NROM has none, unless byte 8 says so or
  there is a battery.
- Patterns that can be written are 8 KiB, 16 KiB for CPROM and 32 KiB for Oeka Kids.
  Those two sizes are used with NES 2.0 as well.
- Some boards have more than one version, and the file does not say which. VRC4
  listens to the address lines of all its versions, and mapper 16 to both chips'
  registers. Mapper 23 is VRC2. Mapper 71 has *Fire Hawk*'s register where that game
  writes it. Mapper 34 is NINA-001 when there are more than 8 KiB of patterns.
  **Mapper 185 does not start without its submapper.**

## When the header is wrong

**nesemu believes the header.** Its one list of games is [for four
players](input.md#four-players). The base has a list that corrects headers, and
sometimes the two differ:

| Game | Difference |
|---|---|
| *City Connection*, *Black Bass*, *Dynamite Bowl*, *Family Block*, *Jongbou* and *Yie Ar Kung-Fu* (Rev 1.2), all of Japan | the name tables. When they are turned around, both emulators agree in memory and in each picture that was compared. That does not say which way is right |
| *Nantettatte!! Baseball* (Japan), alone | Sunsoft-4 with or without the smaller cartridge's slot. One byte differs, in 4 of 3,600 frames |
| *Gauntlet* (USA) and *Super Sprint* (Japan) | the base's list says mapper 206, and the header says 4 |

In an earlier check of 670 games, the name tables differed for 33. Which side is
right is not known for each of them.

## How a game is known

Its id comes from what is in the file without the header, so a corrected header does
not change it. The lab has the list of the releases that it runs
([its README](../../apps/nesemu-lab/README.md)).
