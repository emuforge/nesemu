# Where it differs from its base

nesemu is ported from Nestopia, and [compared with it](../testing.md#the-base). **The
base is where it started, and not the last word.** Where documentation of the
hardware or the games themselves show that the hardware does something else, nesemu
does that, with a test.

| Board | What nesemu does | Why |
|---|---|---|
| FCG-1 and FCG-2 (16.4) | has registers only at `$6000-$7FFF`, writes its counter itself, and has no serial memory | [mapper 16](https://www.nesdev.org/wiki/INES_Mapper_016) |
| LZ93D50 (16.5 and others) | has registers only from `$8000` on. Its serial memory is there only when the header lists it | [mapper 16](https://www.nesdev.org/wiki/INES_Mapper_016) |
| Serial memories (16, 157, 159) | take the highest bit first, and can read and write several bytes in a row | [159](https://www.nesdev.org/wiki/INES_Mapper_159), [157](https://www.nesdev.org/wiki/INES_Mapper_157) |
| Datach (157) | has the second memory only when the header lists it | [157](https://www.nesdev.org/wiki/INES_Mapper_157) |
| *Famicom Jump II* (153) | has its memory only while a register turns it on | [153](https://www.nesdev.org/wiki/INES_Mapper_153) |
| Oeka Kids (96) | has two name tables side by side | [96](https://www.nesdev.org/wiki/INES_Mapper_096), and its games' headers |
| Karaoke Studio (188) | has a bit for its name tables, and bus conflicts. With nothing plugged in, what is left on the bus is read | [188](https://www.nesdev.org/wiki/INES_Mapper_188) |
| MMC1A (155) | always has its memory, and a bit can take the fixed bank from the other half. Only the second differs | [MMC1](https://www.nesdev.org/wiki/MMC1) |
| CNROM with protection (185) | uses the submapper, so four more games start | [185](https://www.nesdev.org/wiki/INES_Mapper_185) |
| X1-005 (207) | each of the two large pattern banks chooses the name tables of one half of the screen | [207](https://www.nesdev.org/wiki/INES_Mapper_207) |
| X1-017 (552) | is there, and its memory needs its three keys. Mapper 82 is the same chip, with other bits for a bank | [X1-017](https://www.nesdev.org/wiki/Taito_X1-017) |
| MMC5's sound (5) | steps its lengths with each step of the envelopes, which is twice as often, plays the shortest waves, and keeps its level when 0 is written. The page says of the first that it "might be" so | [MMC5's sound](https://www.nesdev.org/wiki/MMC5_audio) |
| 5B's sound (69) | ignores writes after a register's number with any high bit. A period of 0 is 1 for the envelope too, and there is a new bit of noise every 32 cycles for each step of its period, not 16 | [5B's sound](https://www.nesdev.org/wiki/Sunsoft_5B_audio) |
| QTa (547) | is there | [547](https://www.nesdev.org/wiki/NES_2.0_Mapper_547), but for what is below |

Every game of these boards that runs on both was compared. The *Oeka Kids* and
*Karaoke Studio* games differ in memory, and all others agree. So games did not show
a fault in these changes. **It does not prove each one, as no game may use it.**

## QTa's characters

A game writes a character's code, and reads back where its picture is. The page
takes `$21` from the row and the column of the code. **nesemu takes `$20`:**

- With `$20`, the games show 受講者番号を入力して下さい。 ("Please enter your student
  number."). Python's decoder reads the same text from the codes that a game writes.
- With `$21`, the text makes no sense, and characters share places in the ROM. A test
  fails then.
- The page's own table is for rows from `$20` on.

## What is not known

| | What nesemu does |
|---|---|
| Which picture QTa has for a code that is no character | it works out a place as for any code. The games write 0 for their nine empty boxes, which show a wrong character |
| QTa's registers at power-on, what `$2007` reads from its second memory, how that is arranged, and which bit makes which kanji colours | guesses, which the code marks |
| Why memory differs in the *Oeka Kids* games | their tablet is the likely cause. All 60 pictures of each agree |
| Why memory differs in the *Karaoke Studio* games | the first bytes that differ have the bits that are left on the bus. That may not be the only cause |
| How long a new VRC6 channel's step is | what the base does: 1 |
| How often MMC5 steps its envelopes | as on the base, 240 times a second. Pictures of the chip look more like every 7,424 cycles, and nobody has measured it |
| How the name tables start on a board that chooses them | side by side, as on the base when its list of games says nothing. For games that are not in its list, the base uses the header |
| Whether PAL and Dendy make [two reads of `$2007` in a row](regions.md) one | what the base does: they do not |
