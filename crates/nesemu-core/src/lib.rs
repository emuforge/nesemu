//! The Nintendo Entertainment System as a library.
//!
//! Front ends of every kind are built on it through emuforge's own interface,
//! and so are the lab and the tests. libretro is a layer on top. The core has no
//! window, sound device, gamepad, clock or file dialog: a front end gives it
//! input and shows what it makes. The same settings, game and input give the
//! same output on every machine.
#![forbid(unsafe_code)]

pub mod apu;
pub mod board;
pub mod boards;
pub mod console;
pub mod cpu;
pub mod fds;
pub mod four_players;
pub mod input;
pub mod palette;
pub mod ppu;
pub mod region;
pub mod sound;

/// What has to be the same for two runs to be the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerOn {
    /// What every byte of RAM holds when the console is turned on.
    pub ram_fill: u8,
    /// What the console's random numbers, if it has any, start from.
    pub seed: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_consoles_are_turned_on_alike_by_default() {
        assert_eq!(PowerOn::default(), PowerOn { ram_fill: 0, seed: 0 });
    }
}
