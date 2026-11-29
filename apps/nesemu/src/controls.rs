//! Which keys and gamepad buttons are which of the console's, and the file that says so.
//!
//! A gamepad's buttons have names by position, as in emuforge's button mapping. This file is for
//! nesemu alone until the shared mapping is there.

use gilrs::{Axis, Button, Gamepad};
use winit::keyboard::KeyCode;

/// The console's buttons, from bit 0.
const NAMES: [&str; 8] = ["a", "b", "select", "start", "up", "down", "left", "right"];

const PAD: [(&str, Button); 17] = [
    ("south", Button::South),
    ("east", Button::East),
    ("west", Button::West),
    ("north", Button::North),
    ("up", Button::DPadUp),
    ("down", Button::DPadDown),
    ("left", Button::DPadLeft),
    ("right", Button::DPadRight),
    ("l1", Button::LeftTrigger),
    ("r1", Button::RightTrigger),
    ("l2", Button::LeftTrigger2),
    ("r2", Button::RightTrigger2),
    ("l3", Button::LeftThumb),
    ("r3", Button::RightThumb),
    ("start", Button::Start),
    ("select", Button::Select),
    ("none", Button::Unknown),
];

macro_rules! keys {
    ($($key:ident)*) => { [$((stringify!($key), KeyCode::$key)),*] };
}
/// The keys that can be chosen, by position. The app's own are not here.
const KEYS: &[(&str, KeyCode)] = &keys!(
    KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS
    KeyT KeyU KeyV KeyW KeyX KeyY KeyZ Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7
    Digit8 Digit9 ArrowUp ArrowDown ArrowLeft ArrowRight Enter Backspace Space ShiftLeft ShiftRight
    ControlLeft ControlRight AltRight Comma Period Slash Semicolon Quote BracketLeft BracketRight
    Minus Equal Numpad0 Numpad1 Numpad2 Numpad3 Numpad4 Numpad5 Numpad6 Numpad7 Numpad8 Numpad9
    NumpadEnter NumpadAdd NumpadDecimal
);

/// How far a stick has to be moved to count as a direction.
const STICK: f32 = 0.5;

/// What `controls.txt` has at first.
pub const DEFAULTS: &str = "\
# nesemu's controls, version 1. A button can have several, with spaces between them.
# Delete this file to get the defaults back.
#
# Gamepad buttons, by where they are: south (Xbox A, PlayStation cross), east, west, north, up,
# down, left, right, l1, r1, l2, r2, l3, r3, start, select, or none.
# The left stick is always the D-pad too.
pad a = east
pad b = south
pad select = select
pad start = start
pad up = up
pad down = down
pad left = left
pad right = right
#
# Keys, by where they are on a US keyboard: KeyA, Digit1, ArrowUp, Enter, Space, ShiftLeft,
# Numpad1 and so on. They are the first player's.
key a = KeyX
key b = KeyZ
key select = Backspace
key start = Enter NumpadEnter
key up = ArrowUp
key down = ArrowDown
key left = ArrowLeft
key right = ArrowRight
";

#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    pad: [Vec<Button>; 8],
    keys: [Vec<KeyCode>; 8],
}

impl Controls {
    /// Reads a controls file. What it does not name has its default.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut controls = Self { pad: Default::default(), keys: Default::default() };
        controls.set(DEFAULTS)?;
        controls.set(text)?;
        Ok(controls)
    }

    fn set(&mut self, text: &str) -> Result<(), String> {
        for (i, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let wrong = |what: &str| format!("line {}: {what}", i + 1);
            let (name, values) = line.split_once('=').ok_or(wrong("there is no ="))?;
            let (kind, name) =
                name.trim().split_once(' ').ok_or(wrong("pad or key comes first"))?;
            let button = NAMES.iter().position(|n| *n == name.trim());
            let button = button.ok_or(wrong("the NES does not have that button"))?;
            let values = values.split_whitespace();
            match kind {
                "pad" => self.pad[button] = find(&PAD, values).map_err(|v| wrong(&v))?,
                "key" => self.keys[button] = find(KEYS, values).map_err(|v| wrong(&v))?,
                _ => return Err(wrong("pad or key comes first")),
            }
        }
        Ok(())
    }

    /// The console's buttons that this key is.
    pub fn key(&self, key: KeyCode) -> u8 {
        bits(|i| self.keys[i].contains(&key))
    }

    /// The console's buttons that are held on a gamepad.
    pub fn gamepad(&self, pad: &Gamepad<'_>) -> u8 {
        self.held(|b| pad.is_pressed(b), (pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)))
    }

    fn held(&self, pressed: impl Fn(Button) -> bool, (x, y): (f32, f32)) -> u8 {
        let stick = [y > STICK, y < -STICK, x < -STICK, x > STICK];
        bits(|i| {
            self.pad[i].iter().any(|&b| b != Button::Unknown && pressed(b))
                || i >= 4 && stick[i - 4]
        })
    }
}

fn bits(on: impl Fn(usize) -> bool) -> u8 {
    (0..8).fold(0, |all, i| all | u8::from(on(i)) << i)
}

fn find<'a, T: Copy>(
    all: &[(&str, T)],
    mut names: impl Iterator<Item = &'a str>,
) -> Result<Vec<T>, String> {
    names.try_fold(Vec::new(), |mut found, name| {
        let value = all.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.push(value.ok_or(format!("{name} is not known"))?.1);
        Ok(found)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_can_be_reached_by_default_on_a_gamepad_and_the_keyboard() {
        let controls = Controls::read("").unwrap();
        assert!((0..8).all(|i| !controls.pad[i].is_empty() && !controls.keys[i].is_empty()));
        assert_eq!(controls.key(KeyCode::KeyX), 1);
        assert_eq!(controls.held(|b| b == Button::South, (0.0, 0.0)), 2);
        assert_eq!(controls.held(|_| false, (1.0, -1.0)), 0xa0, "down and right");
    }

    #[test]
    fn a_file_changes_only_what_it_names() {
        let controls =
            Controls::read("pad a = south west # two\nkey start=Space\npad b = none").unwrap();
        assert_eq!(controls.held(|b| b == Button::West, (0.0, 0.0)), 1);
        assert_eq!(controls.held(|b| b == Button::East, (0.0, 0.0)), 0);
        assert_eq!((controls.key(KeyCode::Space), controls.key(KeyCode::Enter)), (8, 0));
        assert_eq!(controls.key(KeyCode::ArrowUp), 0x10);
    }

    #[test]
    fn a_mistake_says_which_line_it_is_on() {
        for text in ["\npad c = east", "\npad a = easst", "\npad a", "\nmouse a = east"] {
            assert!(Controls::read(text).unwrap_err().starts_with("line 2"), "{text}");
        }
    }
}
