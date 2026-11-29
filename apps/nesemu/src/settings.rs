//! The app's settings: one list of data, which the menu and the settings file are made from.

use forge_menu::{Item, Row, Values};
use nesemu_core::input::Controllers;
use nesemu_core::ppu::{HEIGHT, WIDTH};

pub const FULLSCREEN: usize = 0;
pub const SHAPE: usize = 1;
pub const VSYNC: usize = 2;
pub const SHOW_FPS: usize = 3;
pub const VOLUME: usize = 4;
pub const CONTROLLERS: usize = 5;

pub const RESET: usize = 0;
pub const QUIT: usize = 1;

/// Each setting's name in the file, its values, and its default.
const ALL: [(&str, Values, i32); 6] = [
    ("fullscreen", Values::Toggle, 0),
    ("aspect", Values::Choice(&["4:3", "8:7", "Square", "Stretch"]), 0),
    // The console's rate is not quite a screen's, so the game keeps the time by itself.
    ("vsync", Values::Toggle, 0),
    ("show_fps", Values::Toggle, 0),
    ("volume", Values::Range(0, 100, 5, "%"), 100),
    // "Auto" is what the game's header says.
    (
        "controllers",
        Values::Choice(&["Auto", "Two", "Four", "Light gun", "Power Pad", "Paddle"]),
        0,
    ),
];

const fn row(setting: usize) -> Row {
    Row::Setting(setting, ALL[setting].1)
}

/// The menu's rows.
pub const MENU: [Item; 11] = [
    ("Resume", Row::Resume),
    ("Fullscreen", row(FULLSCREEN)),
    ("Aspect", row(SHAPE)),
    ("VSync", row(VSYNC)),
    ("Show FPS", row(SHOW_FPS)),
    ("Volume", row(VOLUME)),
    ("Plugged in", row(CONTROLLERS)),
    ("Controls", Row::Controls),
    ("Save states", Row::Slots),
    ("Reset game", Row::Ask(RESET, "Reset the game?")),
    ("Quit", Row::Ask(QUIT, "Quit?")),
];

/// The settings' values, by their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings(pub [i32; ALL.len()]);

impl Settings {
    /// Reads a settings file. What it does not have, or what cannot be, has its default.
    pub fn read(text: &str) -> Self {
        let mut values = ALL.map(|(_, _, default)| default);
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let (name, value) = (name.trim(), value.trim());
            let number = || value.parse::<i32>().ok();
            for (i, (_, kind, _)) in ALL.iter().enumerate().filter(|(_, s)| s.0 == name) {
                let read = match kind {
                    Values::Toggle => number().filter(|n| (0..=1).contains(n)),
                    Values::Choice(names) => {
                        names.iter().position(|n| *n == value).map(|n| n as i32)
                    }
                    Values::Range(first, last, ..) => {
                        number().filter(|n| (*first..=*last).contains(n))
                    }
                };
                values[i] = read.unwrap_or(values[i]);
            }
        }
        Self(values)
    }

    /// What is plugged in, when the game is made for this.
    pub fn controllers(&self, game: Controllers) -> Controllers {
        match self.0[CONTROLLERS] {
            1 => Controllers::Two,
            2 => Controllers::Four,
            3 => Controllers::LightGun,
            4 => Controllers::PowerPad,
            5 => Controllers::Paddle,
            _ => game,
        }
    }

    /// The settings as a file.
    pub fn write(&self) -> String {
        ALL.iter()
            .zip(self.0)
            .map(|((name, kind, _), value)| match kind {
                // By its name, so that new choices can be put anywhere.
                Values::Choice(_) => format!("{name} = {}\n", kind.show(value)),
                _ => format!("{name} = {value}\n"),
            })
            .collect()
    }

    /// The picture's width for its height. `None` is the window's shape.
    pub fn shape(&self) -> Option<f64> {
        let square = WIDTH as f64 / HEIGHT as f64;
        match self.0[SHAPE] {
            0 => Some(4.0 / 3.0),
            // A dot of an NTSC picture is this much wider than it is high.
            1 => Some(square * 8.0 / 7.0),
            2 => Some(square),
            _ => None,
        }
    }

    pub fn is_on(&self, setting: usize) -> bool {
        self.0[setting] != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_the_same_after_they_are_written_and_read() {
        let settings = Settings([1, 3, 1, 1, 35, 4]);
        assert_eq!(Settings::read(&settings.write()), settings);
    }

    #[test]
    fn what_cannot_be_is_the_default() {
        let read = Settings::read("volume = 900\naspect=8:7\nodd\nfullscreen = yes\nnew = 4");
        assert_eq!(read, Settings([0, 1, 0, 0, 100, 0]));
        assert_eq!(Settings::read("aspect = 1").0[SHAPE], 0, "a number is not a name");
    }

    #[test]
    fn every_setting_is_in_the_menu() {
        for i in 0..ALL.len() {
            assert!(MENU.iter().any(|(_, r)| *r == row(i)));
        }
    }
}
