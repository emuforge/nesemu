//! Runs a game with nobody looking.

use std::path::{Path, PathBuf};

use forge_lab::picture::{Control, Print};
use forge_lab::report::Outcome;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use nesemu_core::board::LoadError;
use nesemu_core::console::{self, Nes};
use nesemu_core::input::Input;
use nesemu_core::palette;
use nesemu_core::ppu::{HEIGHT, WIDTH};

use crate::record::Record;

/// How often it looks at the picture, in frames.
const LOOK_EVERY: u32 = 30;
/// Pictures further apart than this are different scenes, as in xbemu's lab.
const NEW_SCENE: f64 = 12.0;
/// The most pictures that are kept.
const SCENES_KEPT: usize = 24;
/// A print's size.
const PRINT: (usize, usize) = (32, 24);
/// Pictures are a bonus, so they are small. The site makes smaller ones of them.
const QUALITY: u8 = 80;

/// How often the controls are measured, and for how long something is held, in frames.
const MEASURE_EVERY: u32 = 300;
const HOLD: u32 = 60;
/// How many dots have to change for a measurement: more than a counter's last digit.
const CHANGED: usize = 32;

/// The middle of the picture, for a light gun.
const MIDDLE: (u8, u8) = ((WIDTH / 2) as u8, (HEIGHT / 2) as u8);

const A: u8 = 0x01;
const B: u8 = 0x02;
const START: u8 = 0x08;
const UP: u8 = 0x10;
const DOWN: u8 = 0x20;
const LEFT: u8 = 0x40;
const RIGHT: u8 = 0x80;

/// The pairs of different inputs that are measured, those that tell the most first.
const PAIRS: [[u8; 2]; 3] = [[LEFT, RIGHT], [UP, DOWN], [A, START]];

/// Why a game cannot be started. A published cause has no numbers of their own, so the
/// mapper's is a part of a word.
fn cause(why: &LoadError) -> String {
    match why {
        LoadError::Mapper(n) => format!("this board is not emulated yet: mapper{n}"),
        other => other.to_string(),
    }
}

/// What is held, this many frames after the first picture came. Nothing for four seconds, and
/// then Start and A in turn, which is enough for many menus. In the second half of the run it goes
/// right, with A and B, as Start pauses many games. What else can be plugged in does the same.
fn input(since: u32, second_half: bool) -> Input {
    let Some(time) = since.checked_sub(240) else { return Input::default() };
    let (turn, at) = (time / 100, time % 100);
    let buttons = match (second_half, at) {
        (false, 0..10) if turn % 2 == 0 => START,
        (false, 0..10) => A,
        (true, 0..10) => RIGHT | A,
        (true, 50..60) => RIGHT | B,
        (true, _) => RIGHT,
        _ => 0,
    };
    let pressed = buttons & A != 0;
    Input {
        pads: [buttons, 0, 0, 0],
        aim: pressed.then_some(MIDDLE),
        trigger: pressed,
        mat: if pressed { 0b0110 } else { 0 },
        paddle: 104,
        paddle_button: pressed,
        keys: typed(buttons & START != 0, pressed),
    }
}

/// The keys Return and Space of the Famicom's keyboard.
fn typed(enter: bool, space: bool) -> [u8; 9] {
    let mut keys = [0; 9];
    (keys[0], keys[8]) = (u8::from(enter) << 1, u8::from(space) << 5);
    keys
}

/// The same button on everything that can be plugged in. A light gun points at another side of the
/// picture, a paddle is turned to its end, and a Power Pad has another button.
fn held(buttons: u8, second: bool) -> Input {
    let (x, _) = MIDDLE;
    Input {
        pads: [buttons, 0, 0, 0],
        aim: Some((if second { x + x / 2 } else { x / 2 }, MIDDLE.1)),
        trigger: true,
        mat: if second { 0b1000 } else { 0b0001 },
        paddle: if second { 176 } else { 32 },
        paddle_button: true,
        keys: typed(second, !second),
    }
}

/// Goes on from one state without input, and with each of two. `other` is a console with the same
/// game. The console does the same each time, so whatever differs is what the input did: the noise
/// is measured as anywhere, and is 0. Only the dots that are not the same in all of them are
/// compared, as a small thing that moves is not much of a whole picture.
fn measure(other: &mut dyn Nes, state: &[u8], pair: [u8; 2]) -> Option<Control> {
    let idle = Input { paddle: 104, ..Input::default() };
    let mut pictures = Vec::with_capacity(6);
    for input in [idle, held(pair[0], false), held(pair[1], true)] {
        for _ in 0..2 {
            other.load(state).ok()?;
            (0..HOLD).for_each(|_| other.run_frame(input));
            pictures.push(other.picture().to_vec());
        }
    }
    let same = |dot: &usize| pictures.iter().all(|picture| picture[*dot] == pictures[0][*dot]);
    let changed: Vec<usize> = (0..WIDTH * HEIGHT).filter(|dot| !same(dot)).collect();
    if changed.len() < CHANGED {
        return None;
    }
    let colors = palette::colors(other.region());
    let print = |picture: &Vec<u16>| {
        let dots = changed.iter().flat_map(|&dot| {
            let [r, g, b] = colors[usize::from(picture[dot] & 511)];
            [r, g, b, 0xff]
        });
        Print::from_rgba(changed.len() as u32, 1, &dots.collect::<Vec<u8>>())
    };
    let prints = pictures.iter().map(print).collect::<Option<Vec<_>>>()?;
    Control::measure(&prints[..2], &prints[2..4], &prints[4..])
}

/// The picture where the controls were measured, for whoever looks whether that was the game.
pub fn measured(folder: &Path) -> PathBuf {
    folder.join("control.jpg")
}

fn print_of(rgb: &[u8]) -> Option<Print> {
    let (columns, rows) = PRINT;
    let (w, h) = (WIDTH / columns, HEIGHT / rows);
    let mut small = Vec::with_capacity(columns * rows * 4);
    for cell in 0..columns * rows {
        let (left, top) = (cell % columns * w, cell / columns * h);
        let mut sum = [0; 3];
        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (left + x, top + y))) {
            let dot = &rgb[(y * WIDTH + x) * 3..][..3];
            sum.iter_mut().zip(dot).for_each(|(sum, &v)| *sum += usize::from(v));
        }
        small.extend(sum.map(|sum| (sum / (w * h)) as u8));
        small.push(0xff);
    }
    Print::from_rgba(columns as u32, rows as u32, &small)
}

/// The picture's colours, three bytes for each dot.
fn rgb_of(nes: &dyn Nes) -> Vec<u8> {
    let colors = palette::colors(nes.region());
    nes.picture().iter().flat_map(|&dot| colors[usize::from(dot & 511)]).collect()
}

fn scene(folder: &Path, n: usize) -> PathBuf {
    folder.join(format!("scene{n:02}.jpg"))
}

/// The pictures that a run kept, in their order.
pub fn scenes(folder: &Path) -> Vec<PathBuf> {
    (0..).map(|n| scene(folder, n)).take_while(|path| path.is_file()).collect()
}

fn write_picture(path: &Path, rgb: &[u8]) -> Result<(), String> {
    let mut data = Vec::new();
    let mut encoder = Encoder::new(&mut data, QUALITY);
    encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
    let encoded = encoder.encode(rgb, WIDTH as u16, HEIGHT as u16, ColorType::Rgb);
    encoded.map_err(|e| e.to_string())?;
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs a game for this many of the console's seconds, and notes what it did. Its pictures go
/// into `folder`.
pub fn play(game: &[u8], seconds: u64, folder: &Path, record: &mut Record) -> Result<(), String> {
    let mut nes = match console::load(game, 0) {
        Ok(mut nes) => {
            nes.set_fds_auto_flip(true);
            nes
        }
        Err(why) => {
            (record.outcome, record.why) = (Outcome::BootError, cause(&why));
            return Ok(());
        }
    };
    let mut rgb;
    let (mut seen, mut first) = (Vec::<Print>::new(), None);
    let rate = nes.rate();
    let frames = (seconds as f64 * rate) as u32;
    let mut other = console::load(game, 0).map_err(|why| why.to_string())?;
    other.set_fds_auto_flip(true);
    // The best pair that was proven. Of the same pair the last counts, as it is the most likely
    // to be in the game.
    let mut best = PAIRS.len();
    record.outcome = Outcome::Running;
    for frame in 1..=frames {
        let since = first.map_or(0, |first| frame - first);
        nes.run_frame(input(since, frame > frames / 2));
        record.seconds = f64::from(frame) / rate;
        if nes.is_jammed() {
            record.outcome = Outcome::Fatal;
            record.why = "an instruction stopped the processor".into();
            break;
        }
        if since >= 240 && frame.is_multiple_of(MEASURE_EVERY) && frame + HOLD <= frames {
            let state = nes.save();
            let tried = PAIRS.iter().take(best + 1).enumerate();
            let found = tried
                .filter_map(|(n, &pair)| Some((n, measure(&mut *other, &state, pair)?)))
                .find(|(_, control)| control.proven());
            if let Some((n, control)) = found {
                (best, record.control) = (n, Some(control));
                record.directions = PAIRS[n] != [A, START];
                write_picture(&measured(folder), &rgb_of(&*nes))?;
            }
        }
        if !frame.is_multiple_of(LOOK_EVERY) {
            continue;
        }
        rgb = rgb_of(&*nes);
        let Some(print) = print_of(&rgb).filter(|print| !print.is_blank()) else { continue };
        if first.is_none() {
            first = Some(frame);
            record.first_picture = Some(record.seconds);
        }
        if seen.iter().all(|other| other.distance(&print) > NEW_SCENE) {
            if seen.len() < SCENES_KEPT {
                write_picture(&scene(folder, seen.len()), &rgb)?;
            }
            seen.push(print);
        }
    }
    // One colour is no picture, and the stage says so. It is still what the game shows.
    if seen.is_empty() && frames != 0 {
        rgb = rgb_of(&*nes);
        write_picture(&scene(folder, 0), &rgb)?;
    }
    record.scenes = u32::try_from(seen.len()).unwrap_or(u32::MAX);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games;
    use forge_lab::report::{Stage, signature};

    /// A game of 16 KiB that starts with this program, and has patterns that are not empty.
    fn game(program: &[u8], mapper: u8) -> Vec<u8> {
        let mut file = vec![b'N', b'E', b'S', 0x1a, 1, 1, mapper << 4, mapper & 0xf0];
        file.resize(16, 0);
        let mut bank = vec![0xea; 0x4000];
        bank[..program.len()].copy_from_slice(program);
        bank[0x3ffa..].copy_from_slice(&[0, 0xc0, 0, 0xc0, 0, 0xc0]);
        file.extend(bank);
        file.resize(16 + 0x4000 + 0x2000, 0x55);
        file
    }

    fn played(test: &str, game: &[u8]) -> (Record, usize) {
        let folder = std::env::temp_dir().join(format!("nesemu-lab-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let known = games::all().into_values().next().unwrap();
        let mut record = Record::new(&known);
        play(game, 2, &folder, &mut record).unwrap();
        let kept = scenes(&folder).len();
        let _ = std::fs::remove_dir_all(folder);
        (record, kept)
    }

    #[test]
    fn a_game_that_shows_one_colour_runs_and_is_shown_but_that_is_not_a_picture() {
        // JMP to itself.
        let (record, kept) = played("nothing", &game(&[0x4c, 0x00, 0xc0], 0));
        let run = record.run();
        assert_eq!((run.outcome, run.stage, kept), (Outcome::Running, Stage::Nothing, 1));
        assert_eq!(run.scenes, 0);
        assert!((1.9..=2.0).contains(&run.seconds));
    }

    /// What holding left and right does in this game.
    fn controls(game: &[u8]) -> Option<Control> {
        let load = || console::load(game, 0).unwrap();
        let (mut nes, mut other) = (load(), load());
        (0..10).for_each(|_| nes.run_frame(Input::default()));
        (0..7).for_each(|_| other.run_frame(Input { pads: [A, 0, 0, 0], ..Input::default() }));
        measure(&mut *other, &nes.save(), PAIRS[0])
    }

    #[test]
    fn a_game_that_shows_what_is_held_responds_and_one_that_does_not_look_does_not() {
        // It reads the controller into $00, and shows that number's colour on the whole picture.
        let shows = [
            0xa9, 0x01, 0x8d, 0x16, 0x40, 0xa9, 0x00, 0x8d, 0x16, 0x40, // strobes
            0xa2, 0x08, 0xad, 0x16, 0x40, 0x4a, 0x26, 0x00, 0xca, 0xd0, 0xf7, // reads
            0xad, 0x02, 0x20, 0xa9, 0x3f, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20, //
            0xa5, 0x00, 0x29, 0x3f, 0x8d, 0x07, 0x20, // the colour
            0xa9, 0x3f, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20, // shows it
            0x4c, 0x00, 0xc0,
        ];
        let control = controls(&game(&shows, 0)).expect("the picture changes");
        assert!(control.proven() && control.noise == 0.0, "{control:?}");
        assert_eq!(controls(&game(&[0x4c, 0x00, 0xc0], 0)), None);
    }

    #[test]
    fn a_colour_that_changes_by_itself_is_not_an_answer() {
        // Each time around, the colour is another one, whatever is held.
        let changes = [
            0xe6, 0x00, 0xad, 0x02, 0x20, 0xa9, 0x3f, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06,
            0x20, 0xa5, 0x00, 0x8d, 0x07, 0x20, 0xa9, 0x3f, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d,
            0x06, 0x20, 0x4c, 0x00, 0xc0,
        ];
        assert_eq!(controls(&game(&changes, 0)), None);
    }

    #[test]
    fn a_processor_that_stops_is_not_a_game_that_runs() {
        let (record, _) = played("stops", &game(&[0xea, 0x02], 0));
        assert_eq!(record.outcome, Outcome::Fatal);
        assert!(record.seconds < 0.1 && !record.run().reason.is_empty());
    }

    #[test]
    fn a_board_that_is_not_there_is_a_cause_with_its_mapper() {
        let (record, _) = played("board", &game(&[0xea], 0xfe));
        let run = record.run();
        assert_eq!(run.outcome, Outcome::BootError);
        assert!(run.reason.ends_with("mapper254"), "{}", run.reason);
        assert_eq!(run.reason, signature(&run.reason));
    }

    #[test]
    fn start_is_pressed_only_in_the_first_half_and_nothing_in_the_first_four_seconds() {
        assert!((0..240).all(|t| input(t, false) == Input::default()));
        let held = |second_half| (0..2000).fold(0, |all, t| all | input(t, second_half).pads[0]);
        assert_eq!((held(false), held(true)), (START | A, RIGHT | A | B));
        assert_eq!(input(340, false).aim, Some((128, 120)));
    }
}
