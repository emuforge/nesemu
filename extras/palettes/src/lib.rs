//! **Palettes for nesemu, an extra:** the base's palettes by name, and the player's own `.pal` files.
//!
//! nesemu's own colours are the core's (`nesemu_core::palette`), and are the first choice here.
//! This crate has the others, which its base, Nestopia, has: its colour decoder with five sets of
//! axes, its RGB PPU's palette, and eleven palettes of 64 colours that its libretro port has
//! ([`tables`]). A palette of 64 colours gets the colours of PPUMASK's emphasis as the base makes
//! them. The player's own files are read from the folder [`FOLDER`]: 64 colours (192 bytes), or 512
//! with the emphasis (1,536 bytes).
//!
//! It knows nothing of the app: it takes a choice's place or a file's bytes, and gives 512 colours,
//! in the order of the core's picture (the colour in bits 0 to 5, the emphasis in bits 6 to 8).
//! The app has it unless it is built without its feature `palettes`.
//!
//! Ported from Nestopia's `NstVideoRenderer.cpp` and `NstApiVideo.cpp`, and the libretro port's
//! `libretro.cpp` and `palettes.hpp` (`ATTRIBUTION.md`).
#![forbid(unsafe_code)]

pub mod tables;

use std::f64::consts::PI;

use tables::Table;

/// The folder of the player's own palettes, in the app's data folder.
pub const FOLDER: &str = "palettes";

/// **The choices, by name:** nesemu's own first, which is the core's and not this crate's, then
/// the base's, in the order its libretro port has them.
pub const NAMES: [&str; 18] = [
    "nesemu",
    "Royaltea",
    "CXA2025AS (US)",
    "CXA2025AS (JP)",
    "Consumer",
    "Canonical",
    "Alternative",
    "RGB",
    "PAL",
    "Digital Prime FBX",
    "Magnum FBX",
    "Smooth V2 FBX",
    "Composite Direct FBX",
    "PVM-style D93 FBX",
    "NTSC hardware FBX",
    "NES Classic FBX (fixed)",
    "Restored Wii VC",
    "Wii Virtual Console",
];

/// 512 colours: red, green and blue, for each number of the core's picture.
pub type Colors = [[u8; 3]; 512];

/// How the base's decoder turns a colour's I and Q into red, green and blue: an angle in degrees
/// and a gain for each, and whether it makes yellows stronger.
#[derive(Clone, Copy)]
struct Decoder {
    axes: [(i32, f32); 3],
    boost_yellow: bool,
}

const CANONICAL: Decoder =
    Decoder { axes: [(105, 0.570), (251, 0.351), (15, 1.015)], boost_yellow: false };
const CONSUMER: Decoder =
    Decoder { axes: [(105, 0.78), (236, 0.33), (0, 1.0)], boost_yellow: false };
const ALTERNATIVE: Decoder = Decoder { boost_yellow: true, ..CANONICAL };
const CXA2025AS_JP: Decoder =
    Decoder { axes: [(95, 0.78), (240, 0.3), (0, 1.0)], boost_yellow: false };
const CXA2025AS_US: Decoder =
    Decoder { axes: [(112, 0.83), (252, 0.3), (0, 1.0)], boost_yellow: false };

/// The low and high levels of each row of colours, in the base's units.
const LEVELS: [[f64; 4]; 2] = [[-0.12, 0.00, 0.31, 0.72], [0.40, 0.68, 1.00, 1.00]];

/// What a choice is.
enum Palette {
    Decoded(Decoder),
    /// The RGB PPU's palette: emphasis turns its channels full on.
    Rgb,
    Table(&'static Table),
}

fn palette(choice: usize) -> Option<Palette> {
    use Palette::{Decoded, Rgb, Table};
    Some(match choice {
        1 => Table(&tables::ROYALTEA),
        2 => Decoded(CXA2025AS_US),
        3 => Decoded(CXA2025AS_JP),
        4 => Decoded(CONSUMER),
        5 => Decoded(CANONICAL),
        6 => Decoded(ALTERNATIVE),
        7 => Rgb,
        8 => Table(&tables::PAL),
        9 => Table(&tables::DIGITAL_PRIME_FBX),
        10 => Table(&tables::MAGNUM_FBX),
        11 => Table(&tables::SMOOTHV2_FBX),
        12 => Table(&tables::COMPOSITE_DIRECT_FBX),
        13 => Table(&tables::PVM_STYLE_D93_FBX),
        14 => Table(&tables::NTSC_HARDWARE_FBX),
        15 => Table(&tables::NES_CLASSIC_FBX_FS),
        16 => Table(&tables::RESTORED_WII_VC),
        17 => Table(&tables::WII_VC),
        _ => return None,
    })
}

/// **The colours of a choice, by its place in [`NAMES`],** or None for nesemu's own (0), whose
/// colours are the core's, and for a place that is not there.
#[must_use]
pub fn colors(choice: usize) -> Option<Box<Colors>> {
    let colors = match palette(choice)? {
        Palette::Decoded(decoder) => decoded(decoder),
        Palette::Rgb => built(&tables::RGB_PPU, true),
        Palette::Table(table) => built(table, false),
    };
    Some(colors)
}

/// **The colours of a `.pal` file:** 64 colours, whose emphasis is made as for the base's palettes
/// of 64, or all 512, which are taken as they are.
///
/// # Errors
/// It has another length.
pub fn from_file(bytes: &[u8]) -> Result<Box<Colors>, String> {
    let colour = |at: usize| [bytes[at * 3], bytes[at * 3 + 1], bytes[at * 3 + 2]];
    match bytes.len() {
        192 => Ok(built(&std::array::from_fn(colour), false)),
        1536 => Ok(Box::new(std::array::from_fn(colour))),
        n => Err(format!(
            "a palette has 64 or 512 colours (192 or 1536 bytes), and this has {n} bytes"
        )),
    }
}

/// What the base keeps of a value from 0 to 1.
fn store(value: f64) -> u8 {
    (value * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// What emphasis does to Y, I and Q in the base, with `tint` (1 to 7) and a row's high level.
fn emphasis(tint: usize, s: f64, y: &mut f64, i: &mut f64, q: &mut f64) {
    const TINTS: [u8; 8] = [0, 6, 10, 8, 2, 4, 0, 0];
    if tint == 7 {
        *y = *y * (0.79399 * 1.13) - (0.0782838 * 1.13);
    } else {
        let mut s = s * (0.5 - 0.79399 * 0.5) + 0.0782838 * 0.5;
        *y -= s * 0.5;
        if tint >= 3 && tint != 4 {
            s *= 0.6;
            *y -= s;
        }
        let a = PI / 12.0 * (f64::from(TINTS[tint]) * 2.0 - 7.0);
        *i += a.sin() * s;
        *q += a.cos() * s;
    }
}

/// The base's colour decoder (`Palette::Generate`), with its picture settings at their defaults.
fn decoded(decoder: Decoder) -> Box<Colors> {
    let hue = 33;
    let matrix = decoder.axes.map(|(angle, gain)| {
        let angle = f64::from(angle - hue).to_radians();
        let gain = f64::from(gain) * 2.0;
        (angle.sin() * gain, angle.cos() * gain)
    });
    Box::new(std::array::from_fn(|n| {
        let row = n >> 4 & 3;
        let mut level = [LEVELS[0][row], LEVELS[1][row]];
        let color = n & 0x0F;
        match color {
            0x00 => level[0] = level[1],
            0x0D => level[1] = level[0],
            0x0E.. => level = [0.0, 0.0],
            _ => {}
        }
        let mut y = (level[1] + level[0]) * 0.5;
        let s = (level[1] - level[0]) * 0.5;
        let h = PI / 6.0 * (color as f64 - 3.0);
        let (mut i, mut q) = (h.sin() * s, h.cos() * s);
        let tint = n >> 6 & 7;
        if tint != 0 && color <= 0x0D {
            emphasis(tint, level[1], &mut y, &mut i, &mut q);
        }
        if decoder.boost_yellow {
            let yellowness = i - q;
            if yellowness > f64::EPSILON {
                i += yellowness * (row as f64 / 4.0);
                q -= yellowness * (row as f64 / 4.0);
            }
        }
        matrix.map(|(sin, cos)| store(y + sin * i + cos * q))
    }))
}

/// The base's palettes of 64 colours (`Palette::Build`), with its picture settings at their
/// defaults: each colour goes to Y, I and Q and back, and the emphasis is made in between, by
/// turning channels full on for the RGB PPU, or as [`emphasis`] does.
fn built(from: &Table, rgb_ppu: bool) -> Box<Colors> {
    let matrix = [(90 - 33, 0.570), (236 - 33, 0.351), (-33, 1.015)].map(|(angle, gain)| {
        let angle = f64::from(angle).to_radians();
        (angle.sin() * gain * 2.0, angle.cos() * gain * 2.0)
    });
    Box::new(std::array::from_fn(|n| {
        let (tint, j) = (n >> 6, n & 63);
        let mut rgb = from[j].map(|c| f64::from(c) / 255.0);
        if tint != 0 && rgb_ppu {
            for (channel, value) in rgb.iter_mut().enumerate() {
                if tint & (1 << channel) != 0 {
                    *value = 1.0;
                }
            }
        }
        let [r, g, b] = rgb;
        let mut y = 0.299 * r + 0.587 * g + 0.114 * b;
        let mut i = 0.596 * r - 0.275 * g - 0.321 * b;
        let mut q = 0.212 * r - 0.523 * g + 0.311 * b;
        if tint != 0 && !rgb_ppu && j & 0xF <= 0xD {
            let level = LEVELS[usize::from(j & 0xF != 0xD)][j >> 4 & 3];
            emphasis(tint, level, &mut y, &mut i, &mut q);
        }
        matrix.map(|(sin, cos)| store(y + sin * i + cos * q))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How light a colour is, roughly.
    fn light(colour: [u8; 3]) -> u32 {
        colour.iter().map(|&c| u32::from(c)).sum()
    }

    #[test]
    fn every_name_but_nesemu_s_own_is_a_palette() {
        assert!(colors(0).is_none() && colors(NAMES.len()).is_none());
        for (choice, name) in NAMES.iter().enumerate().skip(1) {
            assert!(colors(choice).is_some(), "{name}");
        }
    }

    #[test]
    fn a_palette_of_64_keeps_its_colours_within_rounding_and_emphasis_darkens_them() {
        // The base's way there and back through Y, I and Q is near enough the same
        let colors = colors(1).unwrap();
        for (n, colour) in tables::ROYALTEA.iter().enumerate() {
            let near = colour.iter().zip(colors[n]).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(near, "{n}: {colour:?} {:?}", colors[n]);
        }
        let white = 0x20;
        assert!((1..8).all(|tint| light(colors[tint << 6 | white]) < light(colors[white])));
        // $xE and $xF have no emphasis
        assert_eq!(colors[7 << 6 | 0x0F], colors[0x0F]);
    }

    #[test]
    fn the_rgb_ppu_turns_channels_full_on() {
        let colors = colors(7).unwrap();
        assert_eq!(colors[0x0F], [0, 0, 0]);
        // Red emphasis on black is red
        let [r, g, b] = colors[1 << 6 | 0x0F];
        assert!(r > 250 && g < 5 && b < 5, "{r} {g} {b}");
    }

    #[test]
    fn the_decoders_give_greys_for_hue_0_and_differ_from_each_other() {
        let canonical = colors(5).unwrap();
        for grey in [0x00, 0x10, 0x20, 0x30] {
            let [r, g, b] = canonical[grey];
            assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "{grey:#x}: {r} {g} {b}");
        }
        assert_eq!(canonical[0x0F], [0, 0, 0]);
        let others = [2, 3, 4, 6].map(|choice| colors(choice).unwrap());
        let differ =
            |other: &Colors| other[0x16] != canonical[0x16] || other[0x28] != canonical[0x28];
        assert!(others.iter().all(|other| differ(other)));
    }

    #[test]
    fn a_file_has_64_or_512_colours() {
        let file: Vec<u8> = tables::ROYALTEA.iter().flatten().copied().collect();
        assert_eq!(from_file(&file).unwrap(), colors(1).unwrap());
        let all: Vec<u8> = (0..1536).map(|n| n as u8).collect();
        let colors = from_file(&all).unwrap();
        assert_eq!((colors[0], colors[511]), ([0, 1, 2], [253, 254, 255]));
        assert!(from_file(&[0; 100]).is_err());
    }
}
