//! nesemu's standalone mode. The app is forge's: this says what the NES is, and joins its core
//! to it.
//!
//! It is a library so that Android, and a front end with several cores in it, can load it: the
//! desktop's `main` (`main.rs`) and Android's `android_main` both start forge-app with
//! [`EMULATOR`], and a front end takes the core as [`CORE`].
#![deny(unsafe_code)]

use forge_app::screen::Screen;
#[cfg(feature = "palettes")]
use forge_app::standalone::Files;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Opens, PLAYERS, Pointer, Setting, Start, Values,
};
use nesemu_core::board::Cartridge;
use nesemu_core::console::{self, Nes};
use nesemu_core::fds;
use nesemu_core::input::{Controllers, Input};
use nesemu_core::palette;
use nesemu_core::ppu::{HEIGHT, WIDTH};
use nesemu_core::region::Region;
use nesemu_core::sound;

const fn button(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// By position, in the order of the core's bits. A is the right button, and B the bottom one.
static BUTTONS: [Button; 8] = [
    button("a", "east"),
    button("b", "south"),
    button("select", "select"),
    button("start", "start"),
    button("up", "up"),
    button("down", "down"),
    button("left", "left"),
    button("right", "right"),
];

/// The keys of the Famicom's keyboard, as [`Input::keys`] has them: eight for each row. They are
/// where a US keyboard has the same letters and signs, and what it does not have is nearby: `:` is
/// `'`, `@` is the key before 1, `^` is `=`, the yen sign is the backslash and `_` is the dot
/// of the numbers at the side. F1 to F8 are 1 to 8 there, and ESC is 0, as some of those keys
/// are the app's. STOP is End, KANA is Page Down, GRPH is the left Alt key, and CLR HOME is Home.
#[rustfmt::skip]
const KEYBOARD: [&str; 72] = [
    "Numpad8", "Enter", "BracketLeft", "BracketRight", "PageDown", "ShiftRight", "Backslash", "End",
    "Numpad7", "Backquote", "Quote", "Semicolon", "NumpadDecimal", "Slash", "Minus", "Equal",
    "Numpad6", "KeyO", "KeyL", "KeyK", "Period", "Comma", "KeyP", "Digit0",
    "Numpad5", "KeyI", "KeyU", "KeyJ", "KeyM", "KeyN", "Digit9", "Digit8",
    "Numpad4", "KeyY", "KeyG", "KeyH", "KeyB", "KeyV", "Digit7", "Digit6",
    "Numpad3", "KeyT", "KeyR", "KeyD", "KeyF", "KeyC", "Digit5", "Digit4",
    "Numpad2", "KeyW", "KeyS", "KeyA", "KeyX", "KeyZ", "KeyE", "Digit3",
    "Numpad1", "Numpad0", "KeyQ", "ControlLeft", "ShiftLeft", "AltLeft", "Digit1", "Digit2",
    "Home", "ArrowUp", "ArrowRight", "ArrowLeft", "ArrowDown", "Space", "Backspace", "Insert",
];

/// The Power Pad's buttons 1 to 12, by where the keys are: three rows of four, as on the mat.
const MAT: [&str; 12] = [
    "Digit7",
    "Digit8",
    "Digit9",
    "Digit0",
    "KeyU",
    "KeyI",
    "KeyO",
    "KeyP",
    "KeyJ",
    "KeyK",
    "KeyL",
    "Semicolon",
];

const REGION: usize = 0;
const CONTROLLERS: usize = 1;
const DOTS: usize = 2;
const DISK_SIDE: usize = 3;
/// Only with the extra `palettes`.
#[cfg(feature = "palettes")]
const PALETTE: usize = 4;

/// The settings, and the palette's after them with the extra `palettes`.
#[cfg(feature = "palettes")]
static SETTINGS: [Setting; 5] = [OWN[0], OWN[1], OWN[2], OWN[3], PALETTE_SETTING];
#[cfg(not(feature = "palettes"))]
static SETTINGS: [Setting; 4] = OWN;

/// nesemu's own colours, the base's palettes by name, or the player's `.pal` files in `palettes/`
/// of the data folder (the extra `palettes`).
#[cfg(feature = "palettes")]
const PALETTE_SETTING: Setting = Setting {
    name: "palette",
    label: "Palette",
    values: Values::Files(Files::new(&nesemu_palettes::NAMES, nesemu_palettes::FOLDER)),
    default: 0,
    at_reset: false,
    on_controls: false,
    excludes: "",
    per_game: false,
};

const OWN: [Setting; 4] = [
    Setting {
        name: "region",
        label: "Region",
        // "Auto" is what the game's header says, here and below.
        values: Values::Choice(&["Auto", "NTSC", "PAL", "Dendy"]),
        default: 0,
        // It is which console it is.
        at_reset: true,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
    Setting {
        name: "controllers",
        label: "Plugged in",
        values: Values::Choice(&[
            "Auto",
            "Two",
            "Four",
            "Light gun",
            "Power Pad",
            "Paddle",
            "Four (Famicom)",
            "Keyboard",
        ]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
    Setting {
        name: "dots",
        label: "Square dots",
        // A dot of an NTSC picture is 8:7 on a television. It is for the aspect "Square".
        values: Values::Choice(&["1:1", "8:7"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
    Setting {
        name: "disk_side",
        label: "Disk side",
        values: Values::Choice(&[
            "Disk 1 Side A",
            "Disk 1 Side B",
            "Disk 2 Side A",
            "Disk 2 Side B",
            "Ejected",
        ]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
];

/// What forge-app runs.
pub static EMULATOR: Emulator = Emulator {
    name: "nesemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["nes", "fds", "qd"],
    buttons: &BUTTONS,
    own_screen: false,
    settings: &SETTINGS,
    help: "\
Keys: arrows or W A S D, X (A), Z (B), Enter (start), Backspace (select)
Gamepad: D-pad or left stick, right button (A), bottom button (B), start, select
What is plugged in is what the game's header says, or what the menu says:
  Light gun           the mouse: left button, or right to shoot beside the screen
  Paddle              the mouse, and its left button
  Power Pad           7 8 9 0, U I O P and J K L ; are its three rows
  Keyboard            your keyboard, where F1 to F8 are 1 to 8 on the number pad, and ESC
                      is 0 there. STOP is End, KANA Page Down, GRPH left Alt, HOME Home
                      Keys that are buttons of the controller press those too
  There is no double click while the mouse is one of these.",
    load: |game, start| Ok(Box::new(Game::load(game, start)?)),
};

/// The console that a value of the setting is, unless it is the header's.
fn region(value: i32) -> Option<Region> {
    match value {
        1 => Some(Region::Ntsc),
        2 => Some(Region::Pal),
        3 => Some(Region::Dendy),
        _ => None,
    }
}

/// What a value of the setting plugs in. `made_for` is what the header says.
fn controllers(value: i32, made_for: Controllers) -> Controllers {
    match value {
        1 => Controllers::Two,
        2 => Controllers::Four,
        3 => Controllers::LightGun,
        4 => Controllers::PowerPad,
        5 => Controllers::Paddle,
        6 => Controllers::FamicomFour,
        7 => Controllers::Keyboard,
        _ => made_for,
    }
}

/// Makes the mouse what a light gun and a paddle do.
fn point(input: &mut Input, Pointer { dot, buttons: [left, right] }: Pointer) {
    input.trigger = left || right;
    // The right button shoots beside the screen.
    input.aim = dot
        .filter(|_| !right)
        .and_then(|(x, y)| Some((x.try_into().ok()?, y.try_into().ok()?)))
        .filter(|&(_, y): &(u8, u8)| usize::from(y) < HEIGHT);
    // The whole picture is the whole way of the paddle.
    let last = WIDTH as i32 - 1;
    let across = dot.map_or(WIDTH as i32 / 2, |(x, _)| x.clamp(0, last));
    input.paddle = (32 + across * 144 / last) as u8;
    input.paddle_button = left;
}

struct Game {
    nes: Box<dyn Nes>,
    /// The game without its header, which can be corrected.
    data: Vec<u8>,
    board: String,
    made_for: Controllers,
    wide_dots: bool,
    /// What the devices do. The controllers' buttons come with each frame.
    input: Input,
    colors: Box<[[u8; 4]; 512]>,
    /// The palette's choices and the player's files (the extra `palettes`).
    #[cfg(feature = "palettes")]
    palettes: Option<Files>,
    /// The sound of the last frame, which has one channel, for both sides.
    sound: Vec<i16>,
}

impl Game {
    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let is_fds = fds::disk::is_fds(game);
        let cartridge =
            (!is_fds).then(|| Cartridge::read(game)).transpose().map_err(|e| e.to_string())?;
        let nes = console::load_in(game, 0, region(settings[REGION]));
        let nes = nes.map_err(|e| e.to_string())?;
        let (data, board) = match cartridge {
            Some(c) => (
                game.get(16..).unwrap_or_default().to_vec(),
                format!("{}, mapper {}", c.board(), c.mapper),
            ),
            None => (
                fds::disk::body(game).to_vec(),
                format!("Famicom Disk System ({} sides)", nes.fds_side_count()),
            ),
        };
        let mut game = Self {
            made_for: nes.controllers(),
            nes,
            data,
            board,
            wide_dots: false,
            input: Input::default(),
            colors: Box::new([[0; 4]; 512]),
            #[cfg(feature = "palettes")]
            palettes: start.files(PALETTE),
            sound: Vec::new(),
        };
        *game.colors = rgba(&palette::colors(game.nes.region()));
        for setting in [CONTROLLERS, DOTS] {
            game.set(setting, settings[setting]);
        }
        #[cfg(feature = "palettes")]
        game.set(PALETTE, settings[PALETTE]);
        point(&mut game.input, Pointer::default());
        Ok(game)
    }
}

/// Colours with an alpha of 255, as the screen takes them.
fn rgba(colors: &[[u8; 3]; 512]) -> [[u8; 4]; 512] {
    colors.map(|[r, g, b]| [r, g, b, 0xff])
}

#[cfg(feature = "palettes")]
impl Game {
    /// Takes a palette: nesemu's own (0), one of the base's by its place, or a file of the
    /// player's. A file that cannot be used leaves nesemu's own, and the log says why.
    fn choose_palette(&mut self, value: i32) {
        let choice = usize::try_from(value).unwrap_or_default();
        let file = self.palettes.and_then(|files| files.path(value));
        let chosen = match file {
            Some(path) => std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| nesemu_palettes::from_file(&bytes))
                .map_err(
                    |why| log::warn!(target: "nesemu", "the palette {}: {why}", path.display()),
                )
                .ok(),
            None => nesemu_palettes::colors(choice),
        };
        let colors = chosen.map_or_else(|| palette::colors(self.nes.region()), |colors| *colors);
        *self.colors = rgba(&colors);
    }
}

impl Console for Game {
    fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    fn about(&self) -> (&'static str, String) {
        ("Board", self.board.clone())
    }

    fn run_frame(&mut self, held: [u16; PLAYERS]) {
        self.nes.run_frame(Input { pads: held.map(|buttons| buttons as u8), ..self.input });
        self.sound.clear();
        self.sound.extend(self.nes.sound().iter().flat_map(|&sample| [sample; 2]));
    }

    fn uses_mouse(&self) -> bool {
        matches!(self.nes.controllers(), Controllers::LightGun | Controllers::Paddle)
    }

    fn set_pointer(&mut self, pointer: Pointer) {
        point(&mut self.input, pointer);
    }

    fn keys(&self) -> &'static [&'static str] {
        if self.nes.controllers() == Controllers::Keyboard { &KEYBOARD } else { &MAT }
    }

    fn set_keys(&mut self, held: u128) {
        if self.nes.controllers() == Controllers::Keyboard {
            self.input.keys = std::array::from_fn(|row| (held >> (8 * row)) as u8);
        } else {
            self.input.mat = held as u16;
        }
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        // Each dot is written once, where the screen wants it.
        let into = screen.pixels(WIDTH as u32, HEIGHT as u32);
        for (out, &dot) in into.as_chunks_mut().0.iter_mut().zip(self.nes.picture()) {
            *out = self.colors[usize::from(dot & 511)];
        }
        Ok(())
    }

    fn square(&self) -> f64 {
        let dot = if self.wide_dots { 8.0 / 7.0 } else { 1.0 };
        WIDTH as f64 / HEIGHT as f64 * dot
    }

    fn sound(&self) -> &[i16] {
        &self.sound
    }

    fn sound_rate(&self) -> f64 {
        sound::RATE.into()
    }

    fn frame_rate(&self) -> f64 {
        self.nes.rate()
    }

    fn set(&mut self, setting: usize, value: i32) {
        match setting {
            CONTROLLERS => self.nes.plug_in(controllers(value, self.made_for)),
            DOTS => self.wide_dots = value == 1,
            DISK_SIDE => {
                let side = match value {
                    0..=3 => Some(value as usize),
                    _ => None,
                };
                self.nes.set_fds_side(side);
            }
            #[cfg(feature = "palettes")]
            PALETTE => self.choose_palette(value),
            _ => {}
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.nes.save()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.nes.load(state)
    }

    fn battery(&self) -> Option<&[u8]> {
        self.nes.battery()
    }

    fn load_battery(&mut self, kept: &[u8]) -> bool {
        self.nes.load_battery(kept)
    }
}

/// The core as a front end takes it: a game is a file that is read whole.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Files };

/// What the desktop knows the app by: its id, its icon and its desktop entry (forge-app's
/// `desktop`). A front end can show the icon too.
pub const DESKTOP: forge_app::desktop::App = forge_app::desktop::App {
    id: "nesemu",
    icon: Some(include_bytes!("../../../packaging/linux/nesemu.png")),
    entry: Some(include_str!("../../../packaging/linux/nesemu.desktop")),
};

/// Does all that the desktop app does.
#[cfg(not(target_os = "android"))]
pub fn main() -> std::process::ExitCode {
    forge_app::desktop::set(DESKTOP);
    forge_app::standalone::main(&EMULATOR)
}

/// Where Android starts the app (forge-app's NativeActivity). A front end with several cores in
/// one library has its own, and turns this one off (the `activity` feature).
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main(&EMULATOR, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NROM, whose header says that it is for a light gun, and for PAL alone.
    fn game() -> Vec<u8> {
        let mut game = b"NES\x1a\x01\x01\0\x08\0\0\0\0\x01\0\0\x08".to_vec();
        game.resize(16 + 0x4000 + 0x2000, 0xea);
        game
    }

    fn pointer(dot: Option<(i32, i32)>, buttons: [bool; 2]) -> Input {
        let mut input = Input::default();
        point(&mut input, Pointer { dot, buttons });
        input
    }

    #[test]
    fn the_gun_points_at_nothing_beside_the_picture_or_with_the_right_button() {
        for dot in [None, Some((-1, 5)), Some((256, 5)), Some((5, -1)), Some((5, 240))] {
            assert_eq!(pointer(dot, [true, false]).aim, None, "{dot:?}");
        }
        let shot = pointer(Some((10, 20)), [true, false]);
        assert_eq!((shot.trigger, shot.aim, shot.paddle_button), (true, Some((10, 20)), true));
        let beside = pointer(Some((10, 20)), [false, true]);
        assert_eq!((beside.trigger, beside.aim, beside.paddle_button), (true, None, false));
    }

    #[test]
    fn the_paddle_goes_all_the_way_across_the_picture_and_no_further() {
        let at = |x| pointer(Some((x, 100)), [false; 2]).paddle;
        assert_eq!([-50, 0, 255, 400].map(at), [32, 32, 176, 176]);
    }

    /// These values of the first settings, and the others at their defaults.
    fn start(first: &[i32]) -> Start {
        let all: Vec<i32> = SETTINGS
            .iter()
            .enumerate()
            .map(|(i, s)| first.get(i).copied().unwrap_or(s.default))
            .collect();
        Start::for_tests(&all)
    }

    #[cfg(feature = "palettes")]
    #[test]
    fn the_palette_is_nesemu_s_own_one_of_the_base_s_or_a_file_and_a_wrong_file_leaves_nesemu_s() {
        let own = rgba(&palette::colors(Region::Ntsc));
        let mut game = Game::load(&game(), &start(&[1, 0, 0])).unwrap();
        assert_eq!(*game.colors, own);
        game.set(PALETTE, 1);
        assert_eq!(*game.colors, rgba(&nesemu_palettes::colors(1).unwrap()));
        // A file of the player's, after the choices
        let folder = std::env::temp_dir().join(format!("nesemu-palette-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = |name: &str| folder.join(name);
        std::fs::write(path("grey.pal"), [0x80; 192]).unwrap();
        std::fs::write(path("short.pal"), [0x80; 100]).unwrap();
        let folder_name: &'static str = folder.to_string_lossy().into_owned().leak();
        let found = Files {
            folder: folder_name,
            found: &["grey.pal", "short.pal"],
            ..Files::new(&nesemu_palettes::NAMES, "palettes")
        };
        game.palettes = Some(found);
        let grey = nesemu_palettes::NAMES.len() as i32;
        game.set(PALETTE, grey);
        assert_eq!(game.colors[0x16], game.colors[0x2A], "every colour is the same grey");
        game.set(PALETTE, grey + 1);
        assert_eq!(*game.colors, own);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_settings_choose_the_console_and_what_is_plugged_in_or_the_header_does() {
        let load = |settings: [i32; 3]| Game::load(&game(), &start(&settings)).unwrap();
        let auto = load([0; 3]);
        assert_eq!(
            (auto.nes.region(), auto.nes.controllers()),
            (Region::Pal, Controllers::LightGun)
        );
        assert!(auto.uses_mouse());
        for (value, region) in [(1, Region::Ntsc), (2, Region::Pal), (3, Region::Dendy)] {
            let game = load([value, 1, 0]);
            assert_eq!((game.nes.region(), game.uses_mouse()), (region, false));
            assert_eq!(game.frame_rate(), region.rate());
        }
        let mut game = load([0, 5, 0]);
        assert_eq!(game.nes.controllers(), Controllers::Paddle);
        game.set(CONTROLLERS, 0);
        assert_eq!(game.nes.controllers(), Controllers::LightGun, "the header's again");
    }

    /// Saves, states and the files' names go by this. It has to stay as it was.
    #[test]
    fn a_games_id_is_made_without_its_header() {
        let (mut other, game) = (game(), game());
        other[12] = 0;
        let data = |file: &[u8]| Game::load(file, &start(&[0; 3])).unwrap().data();
        assert_eq!(data(&game), game[16..]);
        assert_eq!(data(&other), data(&game));
    }

    #[test]
    fn each_key_of_the_keyboard_is_another_one_and_goes_to_its_row() {
        for (i, key) in KEYBOARD.iter().enumerate() {
            assert!(!KEYBOARD[..i].contains(key), "{key}");
        }
        let mut game = Game::load(&game(), &start(&[0, 7, 0])).unwrap();
        assert_eq!(game.keys().len(), 72);
        let at = |key| KEYBOARD.iter().position(|known| *known == key).unwrap();
        game.set_keys(1 << at("Numpad8") | 1 << at("KeyE") | 1 << at("Insert"));
        assert_eq!(game.input.keys, [0x01, 0, 0, 0, 0, 0, 0x40, 0, 0x80]);
        assert_eq!(game.input.mat, 0, "it is not a Power Pad");
    }

    #[test]
    fn both_sides_have_the_same_sound_and_each_dot_four_bytes() {
        let mut game = Game::load(&game(), &start(&[1, 0, 1])).unwrap();
        (0..3).for_each(|_| game.run_frame([0; PLAYERS]));
        assert_eq!(game.sound().len(), 2 * game.nes.sound().len());
        assert!(game.sound().chunks(2).all(|sides| sides[0] == sides[1]));
        let (mut rgba, mut scratch) = (vec![1, 2, 3], Vec::new());
        game.present(&mut Screen::in_memory(&mut rgba, &mut scratch)).unwrap();
        assert_eq!(rgba.len(), 256 * 240 * 4);
        assert!(rgba.chunks(4).all(|dot| dot[3] == 0xff));
        assert!((game.square() - 256.0 / 240.0 * 8.0 / 7.0).abs() < 1e-9);
    }
}
