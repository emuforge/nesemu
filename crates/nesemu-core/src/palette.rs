//! **nesemu's colours: what a television makes of the PPU's measured video signal.** Each
//! colour is computed, and no table of colours is copied. Other palettes are an extra
//! (`extras/palettes`).
//!
//! The 2C02 makes composite video itself ("NTSC video" on the NESdev Wiki): each colour is a square
//! wave between two voltages, or one voltage, and the television decodes it. This makes that signal
//! for a large area of one colour and decodes it the way "NTSC video", "Composite decoding"
//! describes. The only numbers taken are the voltages that were measured, the square waves' phases,
//! and the decoding formulas of SMPTE 170M that the page gives, and one strength of colour that is
//! fitted to a capture of a console (below).
//!
//! What the pages leave to the decoder, and what this one chooses:
//! - Black is 7.5 IRE above the blanking level, as on a US television, and white is the level of
//!   $20. Values beyond are clipped. No gamma or colour space is applied.
//! - The 2C02G's differential phase distortion on NTSC.
//! - The 2C07 and the Dendy's PPU: "PAL video", "Color Phases" puts their colour burst at phase 7
//!   for -U+V and pairs the waves of hues 2 and 3, 1 and 4, and so on, on alternate lines. Decoded
//!   with a delay line, hue h then comes out 15 degrees before the 2C02's hue h. No measured
//!   levels of those PPUs are given, so the 2C02's are used (guess), and emphasis attenuates the
//!   same waves as the 2C02's, with PPUMASK's red and green bits swapped ("PPU registers",
//!   PPUMASK; "NTSC video", "Color Tint Bits").

use crate::region::Region;

/// Voltages into 75 ohms of the low level of $0D, $1D, $2D and $3D, and of the high level of $00,
/// $10, $20 and $30 ("NTSC video", "Terminated measurement", by lidnariq).
const LOW: [f64; 4] = [0.228, 0.312, 0.552, 0.880];
const HIGH: [f64; 4] = [0.616, 0.840, 1.100, 1.100];
/// The same with emphasis attenuating ("0Dem" to "20em" there; $30 is the same as $20).
const LOW_ATTENUATED: [f64; 4] = [0.192, 0.256, 0.448, 0.712];
const HIGH_ATTENUATED: [f64; 4] = [0.500, 0.676, 0.896, 0.896];
/// The 2C02G's differential phase distortion: about -5 degrees more for each row of the palette
/// ("NTSC video", "Differential Phase Distortion": "-2.5° (2C02E) or -5° (2C02G)", an estimate).
/// A capture of a front-loader NES's composite output (below) agrees: fitted, it is -5.1.
const DIFFERENTIAL_PHASE: f64 = -5.0;

/// How strong the colour is, against the decoder's units. A TV's automatic colour control would
/// give about 0.83 from the colour burst that lidnariq measured ("NTSC video": the NES's is 53 IRE
/// where the standard's is 40), but how much colour a set shows also depends on its settings. This
/// is fitted to a measurement: FirebrandX's "Composite Direct (FBX)", which they describe as an
/// unmodified capture of a front-loader NES's composite output (firebrandx.com/nespalette.html).
/// With the hue of the wiki's model, the distortion above and the black level below, 0.645 makes
/// the 60 colours other than $xD to $xF differ from that capture by 6.2 levels of 255 (RMS). The
/// capture itself is not in nesemu.
const SATURATION: f64 = 0.645;

/// A US TV's black: NTSC's "setup" of 7.5 IRE ("NTSC video": "US NTSC is supposed to have a
/// setup ... Japanese NTSC does not"), in units where $1D is 0 and $20, at 110 IRE, is 1. The
/// picture is stretched so that $20 stays white.
const BLACK: f64 = 7.5 / 110.0;

/// The blanking level, which is the level of $1D, and of $xE and $xF.
const BLANK: f64 = 0.312;
/// The level of white, $20.
const WHITE: f64 = 1.100;

/// The waves that emphasis bits 0, 1 and 2 (PPUMASK bits 5, 6 and 7) attenuate on: C, 4 and 8
/// ("NTSC video", "Color Tint Bits").
const EMPHASIS_WAVES: [u8; 3] = [12, 4, 8];

/// Whether the square wave of hue `wave` (1 to 12) is high in half-clock `phase` (0 to 11) of the
/// colour subcarrier ("NTSC video", "Color Phases": wave 1 is high for the first six, and each next
/// wave starts one earlier).
fn wave_high(wave: u8, phase: u8) -> bool {
    (phase + wave - 1) % 12 < 6
}

/// The twelve levels of one subcarrier cycle of `colour` (6 bits) with emphasis bits `emphasis`
/// (as PPUMASK bits 5 to 7, in the 2C02's meaning).
fn signal(colour: u8, emphasis: u8) -> [f64; 12] {
    let hue = colour & 0x0F;
    let level = usize::from(colour >> 4);
    let mut samples = [0.0; 12];
    for (phase, sample) in (0u8..).zip(samples.iter_mut()) {
        // "Color Tint Bits": emphasis does not touch $xE and $xF.
        let attenuated = hue < 14
            && EMPHASIS_WAVES
                .iter()
                .enumerate()
                .any(|(bit, &wave)| emphasis & (1 << bit) != 0 && wave_high(wave, phase));
        let (low, high) = if attenuated {
            (LOW_ATTENUATED[level], HIGH_ATTENUATED[level])
        } else {
            (LOW[level], HIGH[level])
        };
        // "Brightness Levels": $x0 is its high level only, $xD its low level only, $xE and $xF
        // the level of $1D, and $x1 to $xC a square wave between the two.
        *sample = match hue {
            0 => high,
            1..=12 => {
                if wave_high(hue, phase) {
                    high
                } else {
                    low
                }
            }
            13 => low,
            _ => BLANK,
        };
    }
    samples
}

/// Decodes a flat area of one cycle of signal into Y, U and V, where black is 0 and white is 1.
/// `hue_shift` is added to the angle of the colour, in degrees.
fn yuv(samples: &[f64; 12], hue_shift: f64) -> [f64; 3] {
    let mut y = 0.0;
    let mut u = 0.0;
    let mut v = 0.0;
    for (phase, &level) in samples.iter().enumerate() {
        // The middle of half-clock `phase`. The decoder locks to the colour burst, which has wave
        // 8's phase and is -U ("Color Phases"). Wave 8 is high from 5 to 11, around 8; against a
        // carrier of U sin(a) + V cos(a), -U is -sin(a), which peaks a quarter cycle (3) after a =
        // 0. So a = 0 falls at 8 + 3 = 11.
        let time = phase as f64 + 0.5 - 11.0;
        let angle = std::f64::consts::TAU * time / 12.0;
        y += level;
        u += level * angle.sin();
        v += level * angle.cos();
    }
    // "Chroma saturation correction": the product with a sine averages to half its amplitude.
    let y = y / 12.0;
    let u = u * 2.0 / 12.0;
    let v = v * 2.0 / 12.0;
    let (sin, cos) = hue_shift.to_radians().sin_cos();
    let (u, v) = (u * cos - v * sin, u * sin + v * cos);
    // "Normalizing signals": black and white levels.
    let span = WHITE - BLANK;
    let y = (y - BLANK) / span;
    [y, u / span, v / span]
}

/// Y, U and V into red, green and blue, where 0 is black and 1 is white.
fn to_rgb([y, u, v]: [f64; 3]) -> [f64; 3] {
    // "Converting YUV to signal RGB", from SMPTE 170M: Y = 0.299 R + 0.587 G + 0.114 B, with B - Y
    // scaled by 0.492111 into U and R - Y by 0.877283 into V.
    let r = y + v / 0.877_283;
    let b = y + u / 0.492_111;
    let g = (y - 0.299 * r - 0.114 * b) / 0.587;
    [r, g, b]
}

/// Red, green and blue for each of the 512 numbers of the picture: the colour in bits 0 to 5 and
/// PPUMASK's emphasis bits 5 to 7 in bits 6 to 8, as written. On PAL and the Dendy bit
/// 6 is green and bit 7 red, and this is where that is handled.
#[must_use]
pub fn colors(region: Region) -> [[u8; 3]; 512] {
    let mut table = [[0; 3]; 512];
    for (entry, out) in (0u16..).zip(table.iter_mut()) {
        let colour = (entry & 0x3F) as u8;
        let mut emphasis = (entry >> 6) as u8;
        let row = f64::from(colour >> 4);
        let hue_shift = match region {
            // The 2C02G's differential phase distortion for this row.
            Region::Ntsc => DIFFERENTIAL_PHASE * row,
            Region::Pal | Region::Dendy => {
                // PPUMASK bits 5 and 6 are green and red there: as the 2C02's bits 6 and 5.
                emphasis = (emphasis & 4) | ((emphasis & 1) << 1) | ((emphasis & 2) >> 1);
                // PAL's alternate lines cancel the distortion ("NTSC video", "Differential Phase
                // Distortion"), and a PAL set has no hue control.
                -15.0
            }
        };
        let [y, u, v] = yuv(&signal(colour, emphasis), hue_shift);
        let channels = to_rgb([y, u * SATURATION, v * SATURATION]);
        for (byte, value) in out.iter_mut().zip(channels) {
            let value = (value - BLACK) / (1.0 - BLACK);
            *byte = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour of a number on a region.
    fn colour(region: Region, entry: usize) -> [u8; 3] {
        colors(region)[entry]
    }

    #[test]
    fn black_is_black_and_white_is_white() {
        assert_eq!(colour(Region::Ntsc, 0x0F), [0, 0, 0]);
        assert_eq!(colour(Region::Ntsc, 0x1D), [0, 0, 0]);
        assert_eq!(colour(Region::Ntsc, 0x0D), [0, 0, 0]);
        assert_eq!(colour(Region::Ntsc, 0x20), [255, 255, 255]);
        assert_eq!(colour(Region::Ntsc, 0x30), [255, 255, 255]);
    }

    #[test]
    fn the_grey_column_has_no_colour_and_rises_with_the_level() {
        let greys: Vec<[u8; 3]> =
            [0x2D, 0x00, 0x10].iter().map(|&c| colour(Region::Ntsc, c)).collect();
        for grey in &greys {
            assert_eq!(grey[0], grey[1]);
            assert_eq!(grey[1], grey[2]);
        }
        assert!(greys[0][0] < greys[1][0] && greys[1][0] < greys[2][0]);
        // $00: (0.616 - 0.312) / 0.788 of white, 0.386, with the 7.5 IRE of black taken off:
        // (0.386 - 0.068) / (1 - 0.068).
        assert_eq!(greys[1][0], 87);
    }

    #[test]
    fn hue_2_is_blue_hue_6_is_red_and_hue_10_is_green() {
        let blue = colour(Region::Ntsc, 0x12);
        assert!(blue[2] > blue[0] && blue[2] > blue[1], "{blue:?}");
        let red = colour(Region::Ntsc, 0x16);
        assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
        let green = colour(Region::Ntsc, 0x1A);
        assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
    }

    #[test]
    fn red_emphasis_darkens_blue_and_green_more_than_red() {
        let plain = colour(Region::Ntsc, 0x20);
        let red = colour(Region::Ntsc, 0x20 | 0x40);
        assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
        assert!(red[1] < plain[1]);
        // Emphasis leaves $xE and $xF alone.
        assert_eq!(colour(Region::Ntsc, 0x0F | 0x1C0), [0, 0, 0]);
    }

    #[test]
    fn pal_takes_bit_6_as_red_emphasis_and_bit_5_as_green() {
        for (region, red, green) in [(Region::Ntsc, 0x40, 0x80), (Region::Pal, 0x80, 0x40)] {
            let table = colors(region);
            let tint = table[0x20 | red];
            assert!(tint[0] > tint[1] && tint[0] > tint[2], "{region:?} {tint:?}");
            let tint = table[0x20 | green];
            assert!(tint[1] > tint[0] && tint[1] > tint[2], "{region:?} {tint:?}");
        }
        assert_eq!(colors(Region::Dendy), colors(Region::Pal));
    }

    /// The angle of a colour's U and V, in degrees from +U towards +V.
    fn angle(colour: u8, hue_shift: f64) -> f64 {
        let [_, u, v] = yuv(&signal(colour, 0), hue_shift);
        v.atan2(u).to_degrees()
    }

    #[test]
    fn ntsc_hues_are_30_degrees_apart_with_hue_8_on_the_colour_burst() {
        // "NTSC video", "Color Phases": the burst is -U and has wave 8's phase.
        assert!((angle(0x18, 0.0).abs() - 180.0).abs() < 1e-9);
        assert!(angle(0x12, 0.0).abs() < 1e-9);
        assert!((angle(0x16, 0.0) - 120.0).abs() < 1e-9);
        assert!((angle(0x1A, 0.0) + 120.0).abs() < 1e-9);
    }

    #[test]
    fn pal_hues_come_15_degrees_before_ntsc_hues() {
        let [_, u, v] = yuv(&signal(0x12, 0), -15.0);
        assert!((v.atan2(u).to_degrees() + 15.0).abs() < 1e-9);
        assert_ne!(colour(Region::Pal, 0x16), colour(Region::Ntsc, 0x16));
        assert_eq!(colour(Region::Pal, 0x10), colour(Region::Ntsc, 0x10));
    }

    #[test]
    fn the_sky_of_22_is_a_light_blue_with_about_as_much_red_as_green() {
        // The composite capture that `SATURATION` is fitted to has $22 at 142, 137 and 255: a
        // clipped blue with red and green close, neither violet nor cyan.
        let [r, g, b] = colors(Region::Ntsc)[0x22];
        assert!(b == 255 && r.abs_diff(g) <= 10 && (130..160).contains(&r), "{:?}", [r, g, b]);
    }
}
