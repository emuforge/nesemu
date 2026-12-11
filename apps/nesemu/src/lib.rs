//! nesemu's standalone mode. The app is forge's: this says what the NES is, and joins its core
//! to it.
//!
//! It is a library so that Android, and a front end with several cores in it, can load it: the
//! desktop's `main` (`main.rs`) and Android's `android_main` both start forge-app with
//! [`EMULATOR`], and a front end takes the core as [`CORE`].
#![deny(unsafe_code)]

use forge_app::screen::Screen;
#[cfg(feature = "hdnes")]
use forge_app::standalone::CompanionFiles;
#[cfg(feature = "palettes")]
use forge_app::standalone::Files;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Opens, PLAYERS, Pointer, Setting, Start, Values,
};
#[cfg(feature = "autofire")]
use forge_extra_autofire::{Autofire, TurboRate};
#[cfg(feature = "ntsc")]
use forge_extra_ntsc::{NtscFilter, NtscMode};
#[cfg(feature = "overscan")]
use forge_extra_overscan::OverscanPreset;
#[cfg(feature = "speed")]
use forge_extra_speed::ScanlineOverclock;
use nesemu_core::board::Cartridge;
use nesemu_core::console::{self, Nes};
use nesemu_core::fds;
use nesemu_core::input::{Controllers, Input};
use nesemu_core::palette;
use nesemu_core::ppu::{HEIGHT, WIDTH};
use nesemu_core::region::Region;
use nesemu_core::sound;
#[cfg(feature = "hdnes")]
use nesemu_hdnes::HdNes;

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

const fn setting(
    name: &'static str,
    label: &'static str,
    values: Values,
    default: i32,
    at_reset: bool,
) -> Setting {
    Setting {
        name,
        label,
        values,
        default,
        at_reset,
        on_controls: false,
        excludes: "",
        per_game: false,
    }
}

// Flat settings indices ordered from most-used player settings at the top to advanced at bottom.
const REGION: usize = 0;
const CONTROLLERS: usize = 1;
const DOTS: usize = 2;

#[cfg(feature = "palettes")]
const PALETTE: usize = 3;
const AFTER_PALETTE: usize = 3 + cfg!(feature = "palettes") as usize;

#[cfg(feature = "overscan")]
const OVERSCAN: usize = AFTER_PALETTE;
const AFTER_OVERSCAN: usize = AFTER_PALETTE + cfg!(feature = "overscan") as usize;

#[cfg(feature = "ntsc")]
const NTSC_FILTER: usize = AFTER_OVERSCAN;
const AFTER_NTSC: usize = AFTER_OVERSCAN + cfg!(feature = "ntsc") as usize;

const ZAPPER_CROSSHAIR: usize = AFTER_NTSC;
const AFTER_ZAPPER: usize = ZAPPER_CROSSHAIR + 1;

#[cfg(feature = "audio_enhancements")]
const AUDIO_ENHANCE: usize = AFTER_ZAPPER;
const AFTER_AUDIO_ENHANCE: usize = AFTER_ZAPPER + cfg!(feature = "audio_enhancements") as usize;

#[cfg(feature = "speed")]
const CPU_OVERCLOCK: usize = AFTER_AUDIO_ENHANCE;
#[cfg(feature = "speed")]
const NO_SPRITE_LIMIT: usize = AFTER_AUDIO_ENHANCE + 1;
const AFTER_SPEED: usize = AFTER_AUDIO_ENHANCE + 2 * (cfg!(feature = "speed") as usize);

#[cfg(feature = "autofire")]
const TURBO_RATE: usize = AFTER_SPEED;
const AFTER_AUTOFIRE: usize = AFTER_SPEED + cfg!(feature = "autofire") as usize;

#[cfg(feature = "hdnes")]
const HD_PACKS: usize = AFTER_AUTOFIRE;
const AFTER_HDNES: usize = AFTER_AUTOFIRE + cfg!(feature = "hdnes") as usize;

const DISK_SIDE: usize = AFTER_HDNES;
const FDS_FAST_LOAD: usize = DISK_SIDE + 1;
const RAM_POWER_STATE: usize = FDS_FAST_LOAD + 1;

/// Flat list of all core and default-built extra settings, most-used first.
static SETTINGS: &[Setting] = &[
    setting("region", "Region", Values::Choice(&["Auto", "NTSC", "PAL", "Dendy"]), 0, true),
    setting(
        "controllers",
        "Plugged in",
        Values::Choice(&[
            "Auto",
            "Two",
            "Four",
            "Light gun",
            "Power Pad",
            "Paddle",
            "Four (Famicom)",
            "Keyboard",
        ]),
        0,
        false,
    ),
    setting("dots", "Square dots", Values::Choice(&["1:1", "8:7"]), 0, false),
    #[cfg(feature = "palettes")]
    setting(
        "palette",
        "Palette",
        Values::Files(Files::new(&nesemu_palettes::NAMES, nesemu_palettes::FOLDER)),
        0,
        false,
    ),
    #[cfg(feature = "overscan")]
    setting(
        "overscan",
        "Overscan",
        Values::Choice(forge_extra_overscan::STANDARD_CHOICES),
        0,
        false,
    ),
    #[cfg(feature = "ntsc")]
    setting("ntsc_filter", "Video filter", Values::Choice(NtscMode::CHOICES), 0, false),
    setting("zapper_crosshair", "Zapper crosshair", Values::Toggle, 0, false),
    #[cfg(feature = "audio_enhancements")]
    setting(
        "audio_enhance",
        "Audio enhancement",
        Values::Choice(&["Off", "DMC Pop Fix", "Pseudo-Stereo", "DMC Fix + Stereo"]),
        0,
        false,
    ),
    #[cfg(feature = "speed")]
    setting(
        "cpu_overclock",
        "CPU overclock",
        Values::Choice(&forge_extra_speed::SCANLINE_CHOICES),
        0,
        false,
    ),
    #[cfg(feature = "speed")]
    setting("no_sprite_limit", "No sprite limit", Values::Toggle, 0, false),
    #[cfg(feature = "autofire")]
    setting("turbo_rate", "Turbo rate", Values::Choice(&TurboRate::CHOICES), 0, false),
    #[cfg(feature = "hdnes")]
    setting("hd_packs", "HD packs", Values::Toggle, 0, false),
    setting(
        "disk_side",
        "Disk side",
        Values::Choice(&[
            "Auto",
            "Disk 1 Side A",
            "Disk 1 Side B",
            "Disk 2 Side A",
            "Disk 2 Side B",
            "Ejected",
        ]),
        0,
        false,
    ),
    setting("fds_fast_load", "FDS fast load", Values::Choice(&["Console", "Fast"]), 0, false),
    setting(
        "ram_power_state",
        "RAM power-on",
        Values::Choice(&["All 0s", "All 1s", "Random"]),
        0,
        true,
    ),
];

/// What forge-app runs.
pub static EMULATOR: Emulator = Emulator {
    name: "nesemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["nes", "fds", "qd"],
    buttons: &BUTTONS,
    own_screen: false,
    settings: SETTINGS,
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

/// Builds the 2 KiB initial RAM pattern for `ram_power_state` (`0` = all 0s, `1` = all 1s, `2` = deterministic random).
fn initial_ram(mode: i32, game: &[u8]) -> [u8; 0x800] {
    match mode {
        1 => [0xFF; 0x800],
        2 => {
            // Deterministic SplitMix64 seeded from a fast FNV-1a hash of the game bytes.
            let mut state = 0xcbf2_9ce4_8422_2325u64;
            for &b in game.iter().take(4096) {
                state ^= u64::from(b);
                state = state.wrapping_mul(0x0100_0000_01b3);
            }
            let mut ram = [0u8; 0x800];
            for chunk in ram.as_chunks_mut::<8>().0 {
                state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = state;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                *chunk = (z ^ (z >> 31)).to_le_bytes();
            }
            ram
        }
        _ => [0x00; 0x800],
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

/// Draws a high-contrast crosshair centered at `(cx, cy)` inside an RGBA8 buffer.
fn draw_crosshair(
    rgba: &mut [u8],
    width: usize,
    height: usize,
    cx: usize,
    cy: usize,
    scale: usize,
) {
    let put = |buf: &mut [u8], x: isize, y: isize, color: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
            let off = ((y as usize) * width + (x as usize)) * 4;
            if off + 4 <= buf.len() {
                buf[off..off + 4].copy_from_slice(&color);
            }
        }
    };
    let s = scale.max(1) as isize;
    let cx = cx as isize;
    let cy = cy as isize;
    let arm = 5 * s;
    let gap = 2 * s;
    let black = [0, 0, 0, 255];
    let white = [255, 255, 255, 255];

    // Black 1px border around arms.
    for d in gap..=arm {
        for o in -1..=1 {
            put(rgba, cx + d, cy + o, black);
            put(rgba, cx - d, cy + o, black);
            put(rgba, cx + o, cy + d, black);
            put(rgba, cx + o, cy - d, black);
        }
    }
    // White inner arms and center dot.
    for d in gap..=arm {
        put(rgba, cx + d, cy, white);
        put(rgba, cx - d, cy, white);
        put(rgba, cx, cy + d, white);
        put(rgba, cx, cy - d, white);
    }
    put(rgba, cx, cy, white);
}

#[cfg(feature = "audio_enhancements")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AudioEnhance {
    #[default]
    Off,
    DmcPopFix,
    PseudoStereo,
    DmcAndStereo,
}

#[cfg(feature = "audio_enhancements")]
impl AudioEnhance {
    const fn from_value(value: i32) -> Self {
        match value {
            1 => Self::DmcPopFix,
            2 => Self::PseudoStereo,
            3 => Self::DmcAndStereo,
            _ => Self::Off,
        }
    }

    const fn dmc_fix(self) -> bool {
        matches!(self, Self::DmcPopFix | Self::DmcAndStereo)
    }

    const fn stereo(self) -> bool {
        matches!(self, Self::PseudoStereo | Self::DmcAndStereo)
    }
}

/// Optional app-level NES audio post-processor (zero allocations and zero work when Off).
#[cfg(feature = "audio_enhancements")]
#[derive(Default)]
struct AudioPost {
    mode: AudioEnhance,
    prev_in: i32,
    hp_out: i32,
    delay: Vec<i16>,
    delay_pos: usize,
}

#[cfg(feature = "audio_enhancements")]
impl AudioPost {
    /// ~6 ms comb delay at 48 kHz for natural mono-compatible pseudo-stereo.
    const DELAY_LEN: usize = 288;
    /// Maximum single-sample step allowed before slew-clamping DMC pops.
    const POP_SLEW: i32 = 3200;

    fn set_mode(&mut self, value: i32) {
        let next = AudioEnhance::from_value(value);
        if self.mode != next {
            self.mode = next;
            self.prev_in = 0;
            self.hp_out = 0;
            self.delay.clear();
            self.delay_pos = 0;
        }
    }

    fn process(&mut self, mono: &[i16], out: &mut Vec<i16>) {
        out.clear();
        if self.mode == AudioEnhance::Off {
            out.extend(mono.iter().flat_map(|&sample| [sample; 2]));
            return;
        }
        let dmc_fix = self.mode.dmc_fix();
        let stereo = self.mode.stereo();
        if stereo && self.delay.len() != Self::DELAY_LEN {
            self.delay.resize(Self::DELAY_LEN, 0);
            self.delay_pos = 0;
        }
        out.reserve(mono.len() * 2);
        for &raw in mono {
            let mut s = i32::from(raw);
            if dmc_fix {
                // Clamp sudden DC step pops while preserving normal waveforms.
                let diff = s - self.prev_in;
                let clamped = if diff > Self::POP_SLEW {
                    self.prev_in + Self::POP_SLEW
                } else if diff < -Self::POP_SLEW {
                    self.prev_in - Self::POP_SLEW
                } else {
                    s
                };
                // First-order DC-blocking high-pass filter (alpha = 255/256).
                self.hp_out = ((self.hp_out * 255) >> 8) + clamped - self.prev_in;
                self.prev_in = clamped;
                s = self.hp_out.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
            }
            if stereo {
                let delayed = i32::from(self.delay[self.delay_pos]);
                self.delay[self.delay_pos] = s as i16;
                self.delay_pos += 1;
                if self.delay_pos >= Self::DELAY_LEN {
                    self.delay_pos = 0;
                }
                let side = delayed >> 2;
                let left = (s + side).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                let right = (s - side).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                out.push(left);
                out.push(right);
            } else {
                let sample = s as i16;
                out.push(sample);
                out.push(sample);
            }
        }
    }
}

struct Game {
    nes: Box<dyn Nes>,
    /// The game without its header, which can be corrected.
    data: Vec<u8>,
    board: String,
    made_for: Controllers,
    wide_dots: bool,
    zapper_crosshair: bool,
    /// What the devices do. The controllers' buttons come with each frame.
    input: Input,
    colors: Box<[[u8; 4]; 512]>,
    /// The palette's choices and the player's files (the extra `palettes`).
    #[cfg(feature = "palettes")]
    palettes: Option<Files>,
    #[cfg(feature = "overscan")]
    overscan: OverscanPreset,
    #[cfg(feature = "overscan")]
    crop_buf: Vec<u8>,
    #[cfg(feature = "ntsc")]
    ntsc_mode: NtscMode,
    #[cfg(feature = "ntsc")]
    ntsc: NtscFilter,
    #[cfg(feature = "audio_enhancements")]
    audio_post: AudioPost,
    #[cfg(feature = "autofire")]
    turbo_rate: TurboRate,
    #[cfg(feature = "autofire")]
    autofire: Autofire,
    #[cfg(feature = "hdnes")]
    companions: CompanionFiles,
    #[cfg(feature = "hdnes")]
    hdnes_loaded: bool,
    #[cfg(feature = "hdnes")]
    hdnes: HdNes,
    #[cfg(feature = "hdnes")]
    hd_buf: Vec<u8>,
    /// Reusable RGBA frame scratch buffer, lazily allocated only when post-processing is active.
    rgba_buf: Vec<u8>,
    /// The sound of the last frame, left and right in turn.
    sound: Vec<i16>,
}

impl Game {
    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let val = |idx: usize| settings.get(idx).copied().unwrap_or(SETTINGS[idx].default);
        let is_fds = fds::disk::is_fds(game);
        let cartridge =
            (!is_fds).then(|| Cartridge::read(game)).transpose().map_err(|e| e.to_string())?;
        let ram = initial_ram(val(RAM_POWER_STATE), game);
        let nes = console::load_with_ram(game, ram, region(val(REGION)));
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
            zapper_crosshair: false,
            input: Input::default(),
            colors: Box::new([[0; 4]; 512]),
            #[cfg(feature = "palettes")]
            palettes: start.files(PALETTE),
            #[cfg(feature = "overscan")]
            overscan: OverscanPreset::Off,
            #[cfg(feature = "overscan")]
            crop_buf: Vec::new(),
            #[cfg(feature = "ntsc")]
            ntsc_mode: NtscMode::Off,
            #[cfg(feature = "ntsc")]
            ntsc: NtscFilter::new(),
            #[cfg(feature = "audio_enhancements")]
            audio_post: AudioPost::default(),
            #[cfg(feature = "autofire")]
            turbo_rate: TurboRate::Off,
            #[cfg(feature = "autofire")]
            autofire: Autofire::new(),
            #[cfg(feature = "hdnes")]
            companions: start.companions().clone(),
            #[cfg(feature = "hdnes")]
            hdnes_loaded: false,
            #[cfg(feature = "hdnes")]
            hdnes: HdNes::new(),
            #[cfg(feature = "hdnes")]
            hd_buf: Vec::new(),
            rgba_buf: Vec::new(),
            sound: Vec::new(),
        };
        *game.colors = rgba(&palette::colors(game.nes.region()));
        for (idx, setting) in SETTINGS.iter().enumerate() {
            if !setting.at_reset {
                game.set(idx, val(idx));
            }
        }
        point(&mut game.input, Pointer::default());
        Ok(game)
    }

    fn needs_post_video(&self) -> bool {
        let crosshair = self.zapper_crosshair
            && self.nes.controllers() == Controllers::LightGun
            && self.input.aim.is_some();
        #[cfg(feature = "overscan")]
        if !self.overscan.is_off() {
            return true;
        }
        #[cfg(feature = "ntsc")]
        if !self.ntsc_mode.is_off() {
            return true;
        }
        #[cfg(feature = "hdnes")]
        if self.hdnes.is_active() {
            return true;
        }
        crosshair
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
        #[cfg(feature = "autofire")]
        let held = if !self.turbo_rate.is_off() {
            // Rapid-fire on A (bit 0) and B (bit 1) when held.
            const TURBO_MASK: u16 = 0b0011;
            let f = self.autofire.frame();
            let pressed = self.turbo_rate.is_pressed_on_frame(f);
            self.autofire.load_state(f.wrapping_add(1));
            if pressed { held } else { held.map(|pad| pad & !TURBO_MASK) }
        } else {
            held
        };
        self.nes.run_frame(Input { pads: held.map(|buttons| buttons as u8), ..self.input });

        let mono = self.nes.sound();

        #[cfg(feature = "audio_enhancements")]
        self.audio_post.process(mono, &mut self.sound);
        #[cfg(not(feature = "audio_enhancements"))]
        {
            self.sound.clear();
            self.sound.extend(mono.iter().flat_map(|&sample| [sample; 2]));
        }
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
        if !self.needs_post_video() {
            // Fast zero-cost path: each dot is written once, straight to the screen.
            let into = screen.pixels(WIDTH as u32, HEIGHT as u32);
            for (out, &dot) in into.as_chunks_mut::<4>().0.iter_mut().zip(self.nes.picture()) {
                *out = self.colors[usize::from(dot & 511)];
            }
            return Ok(());
        }

        self.rgba_buf.resize(WIDTH * HEIGHT * 4, 0);
        for (out, &dot) in self.rgba_buf.as_chunks_mut::<4>().0.iter_mut().zip(self.nes.picture()) {
            *out = self.colors[usize::from(dot & 511)];
        }

        #[cfg(feature = "hdnes")]
        let (width, height, scale, active_buf) = if let Some((hd_w, hd_h)) =
            self.hdnes.apply_rgba(&self.rgba_buf, WIDTH, HEIGHT, &mut self.hd_buf)
        {
            (hd_w, hd_h, self.hdnes.scale(), &mut self.hd_buf)
        } else {
            (WIDTH, HEIGHT, 1usize, &mut self.rgba_buf)
        };
        #[cfg(not(feature = "hdnes"))]
        let (width, height, scale, active_buf) = (WIDTH, HEIGHT, 1usize, &mut self.rgba_buf);

        if self.zapper_crosshair
            && self.nes.controllers() == Controllers::LightGun
            && let Some((ax, ay)) = self.input.aim
        {
            draw_crosshair(
                active_buf,
                width,
                height,
                usize::from(ax) * scale,
                usize::from(ay) * scale,
                scale,
            );
        }

        #[cfg(feature = "ntsc")]
        self.ntsc.apply_rgba(active_buf, width, height, self.ntsc_mode);

        #[cfg(feature = "overscan")]
        if !self.overscan.is_off() {
            let mut crop = self.overscan.crop();
            crop.top *= scale;
            crop.bottom *= scale;
            crop.left *= scale;
            crop.right *= scale;
            let (cw, ch) = forge_extra_overscan::crop_rgba(
                active_buf,
                width,
                height,
                crop,
                &mut self.crop_buf,
            );
            if cw > 0 && ch > 0 {
                screen.pixels(cw as u32, ch as u32).copy_from_slice(&self.crop_buf);
                return Ok(());
            }
        }

        screen.pixels(width as u32, height as u32).copy_from_slice(active_buf);
        Ok(())
    }

    fn square(&self) -> f64 {
        let dot = if self.wide_dots { 8.0 / 7.0 } else { 1.0 };
        #[cfg(feature = "overscan")]
        let (w, h) = {
            let c = forge_extra_overscan::clamp_crop(WIDTH, HEIGHT, self.overscan.crop());
            (WIDTH - c.left - c.right, HEIGHT - c.top - c.bottom)
        };
        #[cfg(not(feature = "overscan"))]
        let (w, h) = (WIDTH, HEIGHT);
        w as f64 / h as f64 * dot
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
            ZAPPER_CROSSHAIR => self.zapper_crosshair = value != 0,
            DISK_SIDE => match value {
                0 => self.nes.set_fds_auto_flip(true),
                1..=4 => {
                    self.nes.set_fds_auto_flip(false);
                    self.nes.set_fds_side(Some((value - 1) as usize));
                }
                _ => {
                    self.nes.set_fds_auto_flip(false);
                    self.nes.set_fds_side(None);
                }
            },
            FDS_FAST_LOAD => self.nes.set_fds_fast_loading(value == 1),
            #[cfg(feature = "palettes")]
            PALETTE => self.choose_palette(value),
            #[cfg(feature = "overscan")]
            OVERSCAN => {
                self.overscan =
                    OverscanPreset::from_standard_index(usize::try_from(value).unwrap_or(0));
            }
            #[cfg(feature = "ntsc")]
            NTSC_FILTER => {
                self.ntsc_mode = NtscMode::from_index(usize::try_from(value).unwrap_or(0));
                if self.ntsc_mode.is_off() {
                    self.ntsc.reset();
                }
            }
            #[cfg(feature = "audio_enhancements")]
            AUDIO_ENHANCE => self.audio_post.set_mode(value),
            #[cfg(feature = "speed")]
            CPU_OVERCLOCK => {
                let oc = ScanlineOverclock::from_index(usize::try_from(value).unwrap_or(0));
                self.nes.set_extra_scanlines(oc.extra_scanlines());
            }
            #[cfg(feature = "speed")]
            NO_SPRITE_LIMIT => self.nes.set_no_sprite_limit(value != 0),
            #[cfg(feature = "autofire")]
            TURBO_RATE => {
                self.turbo_rate = TurboRate::from_index(usize::try_from(value).unwrap_or(0));
                if self.turbo_rate.is_off() {
                    self.autofire.reset();
                }
            }
            #[cfg(feature = "hdnes")]
            HD_PACKS => {
                let enabled = value != 0;
                if enabled && !self.hdnes_loaded {
                    self.hdnes_loaded = true;
                    let comp = &self.companions;
                    self.hdnes = HdNes::from_companions(|| comp.list(), |name| comp.read(name));
                }
                self.hdnes.set_enabled(enabled);
            }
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

    fn system_ram(&mut self) -> Option<&mut [u8]> {
        Some(self.nes.ram_mut())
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
    fn setting_indices_match_their_entries_and_all_extras_default_to_off() {
        assert_eq!(SETTINGS[REGION].name, "region");
        assert_eq!(SETTINGS[CONTROLLERS].name, "controllers");
        assert_eq!(SETTINGS[DOTS].name, "dots");
        assert_eq!(SETTINGS[ZAPPER_CROSSHAIR].name, "zapper_crosshair");
        assert_eq!(SETTINGS[DISK_SIDE].name, "disk_side");
        assert_eq!(SETTINGS[FDS_FAST_LOAD].name, "fds_fast_load");
        assert_eq!(SETTINGS[RAM_POWER_STATE].name, "ram_power_state");
        assert_eq!(SETTINGS.len(), RAM_POWER_STATE + 1);
        for s in SETTINGS {
            assert_eq!(s.default, 0, "{} must default to 0", s.name);
        }
        #[cfg(feature = "palettes")]
        assert_eq!(SETTINGS[PALETTE].name, "palette");
        #[cfg(feature = "overscan")]
        assert_eq!(SETTINGS[OVERSCAN].name, "overscan");
        #[cfg(feature = "ntsc")]
        assert_eq!(SETTINGS[NTSC_FILTER].name, "ntsc_filter");
        #[cfg(feature = "audio_enhancements")]
        assert_eq!(SETTINGS[AUDIO_ENHANCE].name, "audio_enhance");
        #[cfg(feature = "speed")]
        {
            assert_eq!(SETTINGS[CPU_OVERCLOCK].name, "cpu_overclock");
            assert_eq!(SETTINGS[NO_SPRITE_LIMIT].name, "no_sprite_limit");
        }
        #[cfg(feature = "autofire")]
        assert_eq!(SETTINGS[TURBO_RATE].name, "turbo_rate");
        #[cfg(feature = "hdnes")]
        assert_eq!(SETTINGS[HD_PACKS].name, "hd_packs");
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
        assert!(game.sound().as_chunks::<2>().0.iter().all(|sides| sides[0] == sides[1]));
        let (mut rgba, mut scratch) = (vec![1, 2, 3], Vec::new());
        game.present(&mut Screen::in_memory(&mut rgba, &mut scratch)).unwrap();
        assert_eq!(rgba.len(), 256 * 240 * 4);
        assert!(rgba.as_chunks::<4>().0.iter().all(|dot| dot[3] == 0xff));
        assert!((game.square() - 256.0 / 240.0 * 8.0 / 7.0).abs() < 1e-9);
        assert_eq!(game.system_ram().map(|r| r.len()), Some(0x800));
    }

    #[cfg(feature = "overscan")]
    #[test]
    fn overscan_crops_output_and_off_allocates_nothing() {
        let mut game = Game::load(&game(), &start(&[1, 0, 0])).unwrap();
        game.run_frame([0; PLAYERS]);
        let (mut rgba, mut scratch) = (Vec::new(), Vec::new());
        game.present(&mut Screen::in_memory(&mut rgba, &mut scratch)).unwrap();
        assert_eq!(rgba.len(), 256 * 240 * 4);
        assert_eq!(game.rgba_buf.capacity(), 0);
        assert_eq!(game.crop_buf.capacity(), 0);

        game.set(OVERSCAN, 3); // Both (8px all sides -> 240x224)
        game.present(&mut Screen::in_memory(&mut rgba, &mut scratch)).unwrap();
        assert_eq!(rgba.len(), 240 * 224 * 4);
    }

    #[test]
    fn zapper_crosshair_draws_when_enabled_and_aimed() {
        let mut game = Game::load(&game(), &start(&[1, 3, 0])).unwrap();
        game.set(ZAPPER_CROSSHAIR, 1);
        game.set_pointer(Pointer { dot: Some((100, 100)), buttons: [false, false] });
        game.run_frame([0; PLAYERS]);
        let (mut rgba, mut scratch) = (Vec::new(), Vec::new());
        game.present(&mut Screen::in_memory(&mut rgba, &mut scratch)).unwrap();
        let center = (100 * WIDTH + 100) * 4;
        assert_eq!(&rgba[center..center + 4], &[255, 255, 255, 255]);
    }
}
