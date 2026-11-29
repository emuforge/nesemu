//! The app's settings: one list of data, which the menu and the settings file are made from.

use forge_menu::{Item, Row, Values};

pub const FULLSCREEN: usize = 0;
pub const SHAPE: usize = 1;
pub const SHOW_FPS: usize = 2;
pub const VOLUME: usize = 3;

pub const RESET: usize = 0;
pub const QUIT: usize = 1;

/// Each setting's name in the file, its values, and its default.
const ALL: [(&str, Values, i32); 4] = [
    ("fullscreen", Values::Toggle, 0),
    ("aspect", Values::Choice(&["TV", "Square", "Stretch"]), 0),
    ("show_fps", Values::Toggle, 0),
    ("volume", Values::Range(0, 100, 5, "%"), 100),
];

const fn row(setting: usize) -> Row {
    Row::Setting(setting, ALL[setting].1)
}

/// The menu's rows.
pub const MENU: [Item; 9] = [
    ("Resume", Row::Resume),
    ("Save states", Row::Slots),
    ("Controls", Row::Controls),
    ("Fullscreen", row(FULLSCREEN)),
    ("Aspect", row(SHAPE)),
    ("Show FPS", row(SHOW_FPS)),
    ("Volume", row(VOLUME)),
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
            let Ok(value) = value.trim().parse() else { continue };
            for (i, (known, kind, _)) in ALL.iter().enumerate() {
                let possible = match kind {
                    Values::Toggle => (0..=1).contains(&value),
                    Values::Choice(names) => (0..names.len() as i32).contains(&value),
                    Values::Range(first, last, ..) => (*first..=*last).contains(&value),
                };
                if name.trim() == *known && possible {
                    values[i] = value;
                }
            }
        }
        Self(values)
    }

    /// The settings as a file.
    pub fn write(&self) -> String {
        ALL.iter().zip(self.0).map(|((name, ..), value)| format!("{name} = {value}\n")).collect()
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
        let settings = Settings([1, 2, 1, 35]);
        assert_eq!(Settings::read(&settings.write()), settings);
    }

    #[test]
    fn what_cannot_be_is_the_default() {
        let read = Settings::read("volume = 900\naspect=1\nodd\nfullscreen = yes\nnew = 4");
        assert_eq!(read, Settings([0, 1, 0, 100]));
    }

    #[test]
    fn every_setting_is_in_the_menu() {
        for i in 0..ALL.len() {
            assert!(MENU.iter().any(|(_, r)| *r == row(i)));
        }
    }
}
