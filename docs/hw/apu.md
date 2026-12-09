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
| VRC7 | 85 | done: six FM channels through `forge-ym2413` with clean-room YM2413 patches ([below](#vrc7-sound)) |
| FDS (2C33) | disk | done: 64-step 6-bit wavetable with frequency modulation, dual envelopes and low-pass filter ([Famicom Disk System](fds.md#expansion-audio)) |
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

### VRC7 sound

The base's VRC7 code and its 15 dumped instrument patches were not ported because of their
license and provenance. Instead, VRC7 uses forge's clean-room YM2413 (OPLL) core
(`forge-ym2413`) with six melodic channels active (channels 6–8 and rhythm mode muted) and
`forge-opll-patches::YM2413` (Mitsutaka Okazaki's MIT-licensed clean-room YM2413 instrument
estimates from `emu2413`, not a dump of Konami's VRC7 instrument ROM). The user instrument
(`$00–$07`) plays identically to hardware, while preset instruments 1–15 approximate the VRC7's
voices using YM2413 patches. Writing `$E000` with bit 6 set silences and resets the FM unit.
