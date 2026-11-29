//! Which keys and gamepad buttons are which of the console's, and the file that says so.
//!
//! A gamepad's buttons have names by position, as in emuforge's button mapping. This file is for
//! nesemu alone until the shared mapping is there.

use forge_menu::Control;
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

/// The Power Pad's buttons 1 to 12, by where the keys are: three rows of four, as on the mat.
pub const MAT: [KeyCode; 12] = [
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
    KeyCode::KeyU,
    KeyCode::KeyI,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::Semicolon,
];

/// How far a stick has to be moved to count as a direction.
const STICK: f32 = 0.5;

/// What `controls.txt` has at first.
pub const DEFAULTS: &str = "\
# nesemu's controls, version 2. A button can have several, with spaces between them.
# The menu changes this file. Delete it to get the defaults back.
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
key up = ArrowUp KeyW
key down = ArrowDown KeyS
key left = ArrowLeft KeyA
key right = ArrowRight KeyD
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
        if text.contains("controls, version 1.") {
            controls.add_stick_keys();
        }
        Ok(controls)
    }

    /// Version 1 did not have the keys of the standard keyboard's left stick. They are added
    /// where the player has not chosen other keys, and to nothing else.
    fn add_stick_keys(&mut self) {
        for (i, arrow, letter) in [
            (4, KeyCode::ArrowUp, KeyCode::KeyW),
            (5, KeyCode::ArrowDown, KeyCode::KeyS),
            (6, KeyCode::ArrowLeft, KeyCode::KeyA),
            (7, KeyCode::ArrowRight, KeyCode::KeyD),
        ] {
            if self.keys[i] == [arrow] && !self.keys.iter().any(|keys| keys.contains(&letter)) {
                self.keys[i].push(letter);
            }
        }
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

    /// The controls as a file, with the same explanations as the defaults.
    pub fn write(&self) -> String {
        let mut text = String::new();
        for line in DEFAULTS.lines() {
            let button = |kind: &str| {
                let name = line.strip_prefix(kind)?.split_once(" =")?.0;
                NAMES.iter().position(|n| *n == name)
            };
            if let Some(i) = button("pad ") {
                text += &format!("pad {} = {}\n", NAMES[i], names(&PAD, &self.pad[i]));
            } else if let Some(i) = button("key ") {
                text += &format!("key {} = {}\n", NAMES[i], names(KEYS, &self.keys[i]));
            } else {
                text += line;
                text.push('\n');
            }
        }
        text
    }

    /// What the menu shows.
    pub fn shown(&self) -> Vec<Control> {
        let shown = |i: usize| Control {
            name: match NAMES[i] {
                short @ ("a" | "b") => short.to_uppercase(),
                name => name[..1].to_uppercase() + &name[1..],
            },
            is: [names(&PAD, &self.pad[i]), names(KEYS, &self.keys[i])],
        };
        (0..8).map(shown).collect()
    }

    /// Makes a gamepad's button this one of the console's, if it can be chosen.
    pub fn set_pad(&mut self, button: usize, to: Button) -> bool {
        let known = to != Button::Unknown && PAD.iter().any(|(_, b)| *b == to);
        known && replace(&mut self.pad, button, to)
    }

    /// Makes a key this one of the console's buttons, if it can be chosen.
    pub fn set_key(&mut self, button: usize, to: KeyCode) -> bool {
        KEYS.iter().any(|(_, k)| *k == to) && replace(&mut self.keys, button, to)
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

/// Gives a button something new. What else had it gets what this one had, if it would have
/// nothing left, so that every button can still be pressed.
fn replace<T: Copy + PartialEq>(all: &mut [Vec<T>; 8], button: usize, to: T) -> bool {
    let old = std::mem::replace(&mut all[button], vec![to]);
    for (i, other) in all.iter_mut().enumerate() {
        if i != button && other.contains(&to) {
            other.retain(|b| *b != to);
            if other.is_empty() {
                other.clone_from(&old);
                other.retain(|b| *b != to);
            }
        }
    }
    true
}

fn names<T: PartialEq>(all: &[(&str, T)], values: &[T]) -> String {
    let name = |v: &T| all.iter().find(|(_, known)| known == v).map(|(name, _)| *name);
    values.iter().filter_map(name).collect::<Vec<_>>().join(" ")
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
    fn the_power_pad_has_no_key_of_a_controller_by_default() {
        let controls = Controls::read("").unwrap();
        assert!(MAT.iter().all(|&key| controls.key(key) == 0));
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
    fn controls_are_the_same_after_they_are_written_and_read() {
        let mut controls = Controls::read("").unwrap();
        assert_eq!(controls.write(), DEFAULTS);
        assert!(controls.set_pad(0, Button::West) && controls.set_key(3, KeyCode::Space));
        assert_eq!(Controls::read(&controls.write()).unwrap(), controls);
        assert_eq!(controls.shown()[0].is, ["west", "KeyX"]);
    }

    #[test]
    fn two_buttons_that_trade_places_can_both_still_be_pressed() {
        let mut controls = Controls::read("").unwrap();
        assert!(controls.set_pad(0, Button::South));
        assert_eq!(
            (&controls.pad[0], &controls.pad[1]),
            (&vec![Button::South], &vec![Button::East])
        );
        assert!(controls.set_key(0, KeyCode::Enter), "start still has the other Enter");
        assert_eq!(controls.keys[3], [KeyCode::NumpadEnter]);
        assert!(!controls.set_key(0, KeyCode::F1) && !controls.set_pad(0, Button::Mode));
    }

    #[test]
    fn the_default_keys_are_the_standard_keyboard_s() {
        let controls = Controls::read("").unwrap();
        let pads = ["east", "south", "select", "start", "up", "down", "left", "right"];
        for (i, pad) in pads.into_iter().enumerate() {
            let mut keys = forge_app::basics::standard_keys(pad);
            if i >= 4 {
                keys.extend(forge_app::basics::standard_keys(&format!("left_{pad}")));
            }
            assert_eq!(controls.keys[i], keys, "{pad}");
            assert_eq!(names(&PAD, &controls.pad[i]), pad);
        }
    }

    #[test]
    fn an_old_file_gets_the_new_keys_but_keeps_what_the_player_chose() {
        let old = DEFAULTS.replace("version 2", "version 1");
        let old =
            old.replace(" KeyW", "").replace(" KeyS", "").replace(" KeyA", "").replace(" KeyD", "");
        assert_eq!(Controls::read(&old).unwrap(), Controls::read("").unwrap());
        let chosen = old.replace("key a = KeyX", "key a = KeyW").replace("= ArrowDown", "= KeyK");
        let controls = Controls::read(&chosen).unwrap();
        assert_eq!(controls.key(KeyCode::KeyW), 1, "only A");
        assert_eq!((controls.key(KeyCode::KeyS), controls.key(KeyCode::KeyK)), (0, 0x20));
        assert_eq!(controls.key(KeyCode::KeyD), 0x80);
        let again = Controls::read(&controls.write()).unwrap();
        assert_eq!(again, controls, "and only once");
    }

    #[test]
    fn a_mistake_says_which_line_it_is_on() {
        for text in ["\npad c = east", "\npad a = easst", "\npad a", "\nmouse a = east"] {
            assert!(Controls::read(text).unwrap_err().starts_with("line 2"), "{text}");
        }
    }
}
