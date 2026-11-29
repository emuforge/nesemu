# Sound

`apu.rs` has what a program can tell, such as lengths, the frame counter and its
interrupt. `sound.rs` has what is heard. Both are ported from Nestopia.

## The console's channels

| Channel | What it plays |
|---|---|
| two pulses | four shapes, with an envelope and a sweep |
| triangle | 32 steps, with no volume of its own |
| noise | a long or a short pattern |
| delta modulation (DMC) | samples that DMA reads from the cartridge |

They are mixed at each change, as the console's mixer is not linear, and then
averaged for each sample. There are 48,000 samples a second, in whole numbers. In
3,600 frames of *Super Mario Bros.* and *Crisis Force*, every sample was within 1 of
the base's.

## Cartridges with sound

| Chip | Mapper | State |
|---|---|---|
| Namco 163 | 19 | done: up to eight channels |
| VRC6 | 24, 26 | done: two pulses and a sawtooth |
| MMC5 | 5 | done: two pulses, and a level that the program writes. The level cannot be taken from reads, with its interrupt. No game is known to use that |
| 5B | 69 | done: three tones, noise and an envelope. *Gimmick!* is the only game that plays it, and it uses the tones alone, so only tests check the rest |
| VRC7 | 85 | [silent](#why-vrc7-is-silent). *Lagrange Point* has music that needs it |
| Jaleco's speech | 18, 72, 86, 92 | silent. The games play samples that are in a chip, and not in their files |

**Volume:** the sound of a cartridge has the volume that the base's core gives it. The
base's libretro front end sets a higher one at first, so it is about 18% louder
there. With the core's volumes, 3 games with VRC6 and *Final Lap* (Namco 163) had
99.99% or more of their samples within 1 of the base's, in 3,600 frames. *Gimmick!* (5B)
and *Shin 4 Nin Uchi Mahjong* (MMC5) had 100.00%, rounded to two places.

**MMC5 and 5B [differ from the base](differences.md)** where the hardware's
documentation does. Before that, six games of MMC5 were compared, and each had 100.00%.
*Metal Slader Glory* now has 98.67%. Which of the changes it hears was not looked at.

VRC6's channels start with a length of 1, as on the base. It can be heard: *Mouryou
Senki Madara* turns a channel on before it has written all of its length.

### Why VRC7 is silent

The base has it, and it was not ported:

- **Its 15 instruments are a dump of a ROM in the chip.** It is the chip maker's, and the
  base's license does not cover it. No replacement may be written from it either.
- **The base's code for it was made from an early version of emu2413,** by Mitsutaka
  Okazaki. Newer versions have the MIT license. No terms were found for that version.

Its banks and its counter are here, so *Lagrange Point* runs without that music. Only the
public documentation could be used to add the sound.
