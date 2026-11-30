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
| RAMBO-1 (158) | each 1 KiB bank of patterns chooses its own name table, also when there are four of them in the first half, and nothing at `$A000-$BFFF` chooses name tables. The base takes both tables of a half from one bank, and has a register for name tables at even addresses from `$B000` on | [RAMBO-1](https://www.nesdev.org/wiki/RAMBO-1). *Alien Syndrome* had neither in 3,600 frames with random buttons |
| Color Dreams (11) | has no bus conflicts without a submapper. *Free Fall* (Proto 1) and *Raid 2020* (Beta) need that: they show a title and then a level, and on the base wrong tiles or nothing. The 55 other files that were compared do not say which is right. The base has a list of some games without them | [Color Dreams](https://www.nesdev.org/wiki/Color_Dreams) |
| NINA-001 (34) | writes its memory too when a register is written there | [mapper 34](https://www.nesdev.org/wiki/INES_Mapper_034) |
| Caltron 6-in-1 (41) | has its own bit for the name tables, where the base uses one that chooses patterns. It shows other patterns as soon as the first register chooses them, and has bus conflicts | [mapper 41](https://www.nesdev.org/wiki/INES_Mapper_041) |
| *Action 52* (228) | when 16 KiB of program are there twice, has the bank that the register says, and not twice its number | [mapper 228](https://www.nesdev.org/wiki/INES_Mapper_228) |
| *Maxi 15* (234) | has the bit for ROMs 3 and 4, and bus conflicts. The first version of *Maxi-15 Pack* (Australia), which has 1 MiB of program, shows a game with that bit, and wrong tiles on the base | [mapper 234](https://www.nesdev.org/wiki/INES_Mapper_234) |
| Games in one (41, 46, 228, 234) | go back to their menus when the reset button is pressed. The base does that only for 46, and only for its program | their pages, as linked above. [46](https://www.nesdev.org/wiki/INES_Mapper_046) says only that the base and another emulator do it |
| Codemasters' boards (71) | with an old header, has a register for the name table only at `$9000-$9FFF`. The base has it at `$8000-$9FFF` in smaller games that it does not know, where others write too | [mapper 71](https://www.nesdev.org/wiki/INES_Mapper_071) |
| Games of four in one (232.1) | swaps the two bits that choose a game. The second entry of all seven menus starts the game that the menu names. On the base, six start the third game, and the *Pegasus* one stays at its menu | [submappers](https://www.nesdev.org/wiki/NES_2.0_submappers) |
| 8025 (176) | uses the submapper. Submapper 2 has its 32 KiB of memory, its memory for patterns and its one name table. Its registers start as 0, and banks of patterns are not mixed with the part that was chosen. [What games showed](#mmc3-with-something-changed) | [mapper 176](https://www.nesdev.org/wiki/INES_Mapper_176) |
| KT-008 (224) | has the AA6023's registers, and its memory is off until `$A001` turns it on. The base has one more bit for each bank of program instead | [mapper 224](https://www.nesdev.org/wiki/INES_Mapper_224) |
| Kasheng's (115) | can choose 16 KiB of program, has the program's highest bit, and gives its solder pads as 0 | [mapper 115](https://www.nesdev.org/wiki/INES_Mapper_115) |
| T9552 (249) | has all of its orders, and not only the one that games choose | [T9552](https://www.nesdev.org/wiki/T9552) |
| Gouder's (208) | chooses its name tables with its own register, which is also at `$6800-$6FFF`, and starts with the last 32 KiB | [mapper 208](https://www.nesdev.org/wiki/INES_Mapper_208) |
| 158B (258) | has what is left on the bus in the high bits of its values. The base always has `$50` | a read of nothing |
| AA6023 (268), 334 and 516 | are there | [268](https://www.nesdev.org/wiki/NES_2.0_Mapper_268), [334](https://www.nesdev.org/wiki/NES_2.0_Mapper_334), [516](https://www.nesdev.org/wiki/NES_2.0_Mapper_516) |
| TXC 01-22000-400 (36) | has its chip, and its own latch for the patterns. The base takes both from what is written to `$8400-$FFFE`. *F-15 City War* and *Volley Ball* (Spain) show wrong tiles there, and right ones here | [36](https://www.nesdev.org/wiki/INES_Mapper_036) |
| TXC's chip (132, 173) | counts and inverts. *Rad Racket* (132) and *Puzzle* (173) show wrong tiles on the base, and *F-15 City War* (Taiwan, 173) shows nothing. In *Qi Wang* (Taiwan, 132), four bytes differ: that they are from what the chip gives back is likely | [132](https://www.nesdev.org/wiki/INES_Mapper_132), [173](https://www.nesdev.org/wiki/INES_Mapper_173) |
| JV001 (136, 147, 172) | is there. The base has a latch, and adds 3 to it for 136. *Die Bian* (136) shows wrong tiles there. All others agree | [136](https://www.nesdev.org/wiki/INES_Mapper_136), [147](https://www.nesdev.org/wiki/INES_Mapper_147), [172](https://www.nesdev.org/wiki/INES_Mapper_172) |
| Super Mega P-4070 (172) | chooses its name tables, and starts as if the chip inverts. **The last is a guess:** the title of *Venice Beach Volleyball* is drawn before the game uses the chip, and is not there otherwise | the first: [172](https://www.nesdev.org/wiki/INES_Mapper_172). The second: the title |
| 8259D (137) | has its values for the name tables the other way around. Only then do the stones that *The Great Wall* scrolls to fit at the screen's edge. With "simple" on, its banks are as documented. Its game did not use that | [137](https://www.nesdev.org/wiki/INES_Mapper_137) |
| Sachen's 74LS374N (150) | can be read, has fewer registers that choose banks, and other name tables for two of its four values. *Olympic I.Q.* (Korea) shows a logo and a year that the base does not. In *Chess Academy*, one byte differs from frame 1,493 on, and why is not known | [150](https://www.nesdev.org/wiki/INES_Mapper_150) |
| TC-112 (193) | has a register for the name tables | [193](https://www.nesdev.org/wiki/INES_Mapper_193) |
| DIS23C01 (156) | has one register less, and shows other name tables at once | [156](https://www.nesdev.org/wiki/INES_Mapper_156) |
| FC-001 (163) | chooses the patterns by the part of the name table and not by the line, has the bit that can be flipped, and starts with bank 3. *Chongwu Gaoda Zhan Ji*'s title has wrong tiles on the base | [163](https://www.nesdev.org/wiki/INES_Mapper_163) |
| cy2000-3 (164) | has its serial memory, and its name tables. Its bits for the program are as documented, and not as on the base. *Yingtao Xiao Wanzi* agrees | [164](https://www.nesdev.org/wiki/INES_Mapper_164) |
| Hengge Dianzi (177) | has banks of memory | [177](https://www.nesdev.org/wiki/INES_Mapper_177) |
| FS305 (178) | has all four modes and banks of memory, and shows a new bank after any write. The two releases of *Boxing Soccer* need the last, and stay black on the base | [178](https://www.nesdev.org/wiki/INES_Mapper_178) |
| Mapper 212 | has a bit that can be read | [212](https://www.nesdev.org/wiki/INES_Mapper_212) |
| Mapper 227 | has the memory that a header lists. Its three games do not start on the base, which has none | [227](https://www.nesdev.org/wiki/INES_Mapper_227) |
| Mapper 242 | chooses its name tables, and can have 16 KiB there twice, as it starts. *Shanghai Tycoon* only starts with that. The ship of *Juezhan Taipingyang* and the poem of *Sanguo Taoyuan Ji* are whole only with those name tables | [242](https://www.nesdev.org/wiki/INES_Mapper_242) |
| *Fengshenbang* (246) | has only 2 KiB of memory, and another bank for the vectors. In the runs, only one byte of the stack differed, in 20 frames. That it is from a read where the base has memory is likely | [246](https://www.nesdev.org/wiki/INES_Mapper_246) |
| *Golden Five* (104) | can choose a game without locking | [Pegasus 5 in 1](https://www.nesdev.org/wiki/PEGASUS_5_IN_1) |
| *Mi Hun Che* (27) | takes its name table from the same bit of the address as its patterns | [27](https://www.nesdev.org/wiki/INES_Mapper_027) |
| QTa (547) | is there | [547](https://www.nesdev.org/wiki/NES_2.0_Mapper_547), but for what is below |

Every game of these boards that runs on both was compared, but for the unlicensed
boards below. The *Oeka Kids* and *Karaoke Studio* games differ in memory, and all
others agree. So games did not show
a fault in these changes. **It does not prove each one, as no game may use it.**

**The unlicensed boards are 11, 34's NINA-001, 38, 41, 46, 71, 79, 113, 133, 144, 148, 228, 232 and 234.**
Their games were compared for 30 to 100 seconds, without newer games and without adult titles and those
that could be. `Why` above says where games show which side is right. Otherwise only the documentation says it:

- *Impossible Mission II* (34) does not differ from the base. Five of Caltron's six games (41) do not either,
  and the sixth was not started.
- *Action 52* (228) did not put 16 KiB there twice in the 18 games on its menu's first page, with about 15
  seconds for each. The others were not started.
- After a reset in a game, one cartridge each of 41, 46 and 228, and two of 234, showed how they
  start, and then their menu or, on 234, a page of text.

## MMC3 with something changed

The boards of 74, 115, 176, 189, 192, 208, 224, 249, 250, 258, 262, 268, 334, 512 and 516
ran 60 releases in the lab, and all show a picture. The others than 268, 334 and 516 were compared with the base for 1,800
frames, as on the console that their header says. For one for both NTSC and PAL, that was NTSC.

- **Memory after every frame agrees in all 16 releases of 74, 115, 189, 192, 208, 249,
  250, 258, 262 and 512.** So does every one of ten pictures of each in which both
  show more than one colour: 8 to 10 of them.
- **176: the base shows one colour in 24 of its 30 releases.** Ten pictures of each
  were looked at for that. nesemu shows more than one colour in all 30. The base's
  other six are *Xinghe Zhanshi*, *Xiao Boshi* (*Zhili Xiao...*) and *Fengyun*
  (970100684), whose pictures agree and whose memory does not,
  and *Da Fuweng II* (8 of 10 pictures agree), *Jian Wuzhe* (7 of 9) and *Moyu
  Yingxiong Chuan* (none of 10). Why the first differs is not known. The last
  stays at a company's name with wrong characters on the base, and *Jian Wuzhe* goes
  black where nesemu shows a room.
- **224: the base shows one colour,** and nesemu a title, a map and a menu.
- 268, 334 and 516 cannot be compared, as the base does not have them.

**A picture of one colour agrees with any other** in forge's comparison, as it lets
each colour stand for any other. So what it says of pictures means nothing where the base shows nothing.

That Waixing's 74 and 192 always have their memory, and can show one name table, is
only the base's word. [Their page](https://www.nesdev.org/wiki/INES_Mapper_074) says
that the base does the second.
**Games of the boards from Asia were compared too, for 1,800 frames with one script of
buttons:** those of mappers 27, 36, 81, 104, 112, 132, 136 to 139, 141, 143, 145, 147, 150, 156,
163, 164, 172, 173, 177, 178, 190, 193, 212, 216, 227, 240 to 242, 244, 246 and 521. Each one ran on
the kind of console that its header names, on both. Of 114 releases, 85 agree in memory after each
frame and in all 30 pictures. The others:

| Games | What differs |
|---|---|
| 19 that are wrong on the base, or do not start there | named above. *Juezhan Taipingyang* has three releases |
| *Qi Wang* (132), *Chess Academy* (150), *Fengshenbang* (246, three releases) | a few bytes, as above |
| both games of mapper 143 | only memory that they never write. The base starts it with other values for them. They start here, and all pictures agree |
| *Sanguozhi - Chibi zhi Zhan* (112) | two bytes. The header lists memory, and the base's list does not |
| *War in the Gulf* (193) and *Yongzhe Dou Elong VIII* (242) | two or three bytes of the stack, in one frame and in two. Why is not known |

A picture of one colour agrees with any other, so the memory matters more. All 114 games show pictures here.

## QTa's characters

A game writes a character's code, and reads back where its picture is. The page
takes `$21` from the row and the column of the code. **nesemu takes `$20`:**

- With `$20`, the games show 受講者番号を入力して下さい。 ("Please enter your student
  number."). Python's decoder reads the same text from the codes that a game writes.
- With `$21`, the text makes no sense, and characters share places in the ROM. A test
  fails then.
- The page's own table is for rows from `$20` on.

## RAMBO-1

Its counter is the base's, and all of its games agree with the base in memory after
each frame. [Its page](https://www.nesdev.org/wiki/RAMBO-1) differs, and says itself
that a part of it has to be refined. **Games did not show which side is right:**

| | The base, and nesemu | The page |
|---|---|---|
| A write to `$C001` | the 4 cycles of a step go on as they were | a new step begins |
| A reload | sets the lowest bit if the latch is not 0. It also sets bit 1 if the latch was written while cycles were counted, and can add 1 after many steps. A latch of 1 is always 0 | only sets the lowest bit if the latch is not 0 |

- *Skull & Crossbones* is the only game that was seen to count cycles. With a new
  step at `$C001`, three of its interrupts came at steadier times: their standard
  deviation went from 8.6, 6.5 and 6.3 dots to 5.8, 4.9 and 5.5. **The picture did
  not get steadier.** In 60 frames, line 9 changed 14 times and not 2, and line 131
  still changed 40 times and not 42.
- With the page's reload alone, 215 of the 935 frames that were compared had four
  interrupts of that game a line earlier. With both of the page's rules, none had.
- So line 131, at the edge of that game's status bar, is not steady with any of
  them. The page says that most emulators show a wrong line there.

## What is not known

| | What nesemu does |
|---|---|
| Which picture QTa has for a code that is no character | it works out a place as for any code. The games write 0 for their nine empty boxes, which show a wrong character |
| QTa's registers at power-on, what `$2007` reads from its second memory, how that is arranged, and which bit makes which kanji colours | guesses, which the code marks |
| Why memory differs in the *Oeka Kids* games | their tablet is the likely cause. All 60 pictures of each agree |
| Why memory differs in *BMX Simulator* (World) (71) and *Chiller* (USA) (11) | they differ in 26 of 6,000 frames and in 2 of 1,800, and are the same at the end. Only the first two such frames of each were looked at: one to three bytes differ. Every picture that was compared agrees |
| Whether Rumble Station (46) has bus conflicts | as on the base, it has |
| Why memory differs in the *Karaoke Studio* games | the first bytes that differ have the bits that are left on the bus. That may not be the only cause |
| Why memory differs in *Xinghe Zhanshi*, *Xiao Boshi* and *Fengyun* (970100684) (176) | it differs in 514 to 545 of 1,800 frames. The first bytes that differ are on the stack, and all ten pictures of each agree. The base runs the first as mapper 179, from its list of games, and the second on its board for 128 KiB. Whether that is the cause is not known, and nothing explains the third |
| Whether a write to the program of an 8025 changes only its latch while it has one | it does, as on the base for submapper 1. For the mode like UNROM, it is a guess |
| How the mask for the AA6023's own banks of patterns applies, and which address lines Sachen's 262 and 512 need | what their pages say, which is "probably" for the lines. No game was seen to show the mask |
| How the jumper of 334 was set | to the menu without repeated games, as its name is *5-in-1*. A guess |
| How RAMBO-1 reloads its counter, and whether `$C001` begins a new step | [what the base does](#rambo-1) |
| RAMBO-1's other order of the banks of program | what the base and the page say. No game used it in 3,600 frames |
| How long a new VRC6 channel's step is | what the base does: 1 |
| How often MMC5 steps its envelopes | as on the base, 240 times a second. Pictures of the chip look more like every 7,424 cycles, and nobody has measured it |
| How the name tables start on a board that chooses them | side by side, as on the base when its list of games says nothing. For games that are not in its list, the base uses the header |
| Whether PAL and Dendy make [two reads of `$2007` in a row](regions.md) one | what the base does: they do not |

## Boards that the base does not have

Mappers [290](https://www.nesdev.org/wiki/NES_2.0_Mapper_290),
[299](https://www.nesdev.org/wiki/NES_2.0_Mapper_299),
[533](https://www.nesdev.org/wiki/NES_2.0_Mapper_533),
[553](https://www.nesdev.org/wiki/NES_2.0_Mapper_553) and
[558](https://www.nesdev.org/wiki/NES_2.0_Mapper_558) are written from their pages, as the base
refuses them. Each of their seven games was seen past its title. Not known, or
not seen in a game:

- **290 and 299:** what they start with. Here it is as if 0 was written.
- **290:** what is at `$C000` when a game has 16 KiB. Here it is what is at `$8000`.
- **533:** on hardware, the program and the latch can disagree when it is read, and the game tries
  again up to ten times. Here the latch always wins. Which bit is read where follows from a diagram.
- **558:** what the other bits of `$5500` are. Here they are 0. Writing the 93C66 takes no time, and
  its other commands are as they commonly are for this chip. No game's save was tried.

**The keyboard can be turned off** by what is written to `$4016`, and then its keys are read as
0. The base does not do that. [The hardware does](https://www.nesdev.org/wiki/Family_BASIC_Keyboard).
