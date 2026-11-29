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
| VRC7 | 85 | silent. *Lagrange Point* has music that needs it |
| MMC5 | 5 | silent. A console for the US does not play it |
| 5B | 69 | silent |
| Jaleco's speech | 18, 72, 86, 92 | silent. The games play samples that are in a chip, and not in their files |

**Volume:** the sound of a cartridge has the volume that the base's core gives it. The
base's libretro front end sets a higher one at first, so it is about 18% louder
there. With the core's volumes, 3 games with VRC6 and *Final Lap* (Namco 163) had
99.99% or more of their samples within 1 of the base's, in 3,600 frames.

VRC6's channels start with a length of 1, as on the base. It can be heard: *Mouryou
Senki Madara* turns a channel on before it has written all of its length.
