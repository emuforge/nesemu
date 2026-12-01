//! The colours that a television makes of the PPU's signal.
//!
//! Ported from Nestopia's `NstVideoRenderer.cpp`, with the decoder that `NstApiVideo.cpp` calls
//! canonical (`ATTRIBUTION.md`).

use std::f64::consts::PI;

const LOW: [f64; 4] = [-0.12, 0.00, 0.31, 0.72];
const HIGH: [f64; 4] = [0.40, 0.68, 1.00, 1.00];
/// The angle and gain of red, green and blue. The base also has these gains with angles that are
/// 15 degrees less, but those are for palettes that are already red, green and blue.
const AXES: [(f64, f64); 3] = [(105.0, 0.570), (251.0, 0.351), (15.0, 1.015)];
const HUE: f64 = 33.0;
const TINTS: [f64; 8] = [0.0, 6.0, 10.0, 8.0, 2.0, 4.0, 0.0, 0.0];

/// Red, green and blue for each value of a picture: a colour, and the tint above it.
pub fn colors() -> [[u8; 3]; 512] {
    std::array::from_fn(color)
}

fn color(n: usize) -> [u8; 3] {
    let (hue, level, tint) = (n & 15, n >> 4 & 3, n >> 6 & 7);
    let (low, high) = match hue {
        0 => (HIGH[level], HIGH[level]),
        13 => (LOW[level], LOW[level]),
        14.. => (0.0, 0.0),
        _ => (LOW[level], HIGH[level]),
    };
    let mut y = (high + low) * 0.5;
    let s = (high - low) * 0.5;
    let angle = PI / 6.0 * (hue as f64 - 3.0);
    let (mut i, mut q) = (angle.sin() * s, angle.cos() * s);
    if tint == 7 && hue <= 13 {
        y = y * (0.79399 * 1.13) - 0.0782838 * 1.13;
    } else if tint != 0 && hue <= 13 {
        let mut s = high * (0.5 - 0.79399 * 0.5) + 0.0782838 * 0.5;
        y -= s * 0.5;
        if tint >= 3 && tint != 4 {
            s *= 0.6;
            y -= s;
        }
        let angle = PI / 12.0 * (TINTS[tint] * 2.0 - 7.0);
        i += angle.sin() * s;
        q += angle.cos() * s;
    }
    AXES.map(|(angle, gain)| {
        let angle = (angle - HUE).to_radians();
        let value = y + angle.sin() * gain * 2.0 * i + angle.cos() * gain * 2.0 * q;
        (value * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greys_are_grey_and_hues_are_what_players_know() {
        let colors = colors();
        assert_eq!((colors[0x0f], colors[0x30]), ([0; 3], [255; 3]));
        assert!(colors[0x00].iter().all(|&c| c == colors[0x00][0]));
        let [r, g, b] = colors[0x16];
        assert!(r > 2 * g && r > 2 * b, "red: {r} {g} {b}");
        let [r, g, b] = colors[0x2a];
        assert!(g > r && g > b, "green: {r} {g} {b}");
        let [r, g, b] = colors[0x12];
        assert!(b > r && b > g, "blue: {r} {g} {b}");
    }

    /// What the base's core shows with its canonical palette, seen in all three of a dot's bytes.
    #[test]
    fn the_sky_of_super_mario_bros_is_the_bases_and_not_purple() {
        assert_eq!(colors()[0x22], [146, 144, 255]);
    }

    #[test]
    fn each_tint_keeps_its_own_colour_the_brightest_and_all_three_darken() {
        let colors = colors();
        for (channel, tint) in [1, 2, 4].into_iter().enumerate() {
            let c = colors[tint << 6 | 0x10];
            assert!((0..3).all(|other| other == channel || c[other] < c[channel]), "{tint}: {c:?}");
        }
        assert!((0..3).all(|i| colors[7 << 6 | 0x10][i] < colors[0x10][i]));
    }
}
