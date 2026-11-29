//! Runs a game with nobody looking.

use std::path::{Path, PathBuf};

use forge_lab::picture::Print;
use forge_lab::report::Outcome;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use nesemu_core::board::LoadError;
use nesemu_core::console;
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

/// The middle of the picture, for a light gun.
const MIDDLE: (u8, u8) = ((WIDTH / 2) as u8, (HEIGHT / 2) as u8);

const A: u8 = 0x01;
const B: u8 = 0x02;
const START: u8 = 0x08;
const RIGHT: u8 = 0x80;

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
    }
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
        Ok(nes) => nes,
        Err(why) => {
            (record.outcome, record.why) = (Outcome::BootError, cause(&why));
            return Ok(());
        }
    };
    let colors = palette::colors();
    let mut rgb = vec![0; WIDTH * HEIGHT * 3];
    let (mut seen, mut first) = (Vec::<Print>::new(), None);
    let rate = nes.rate();
    let frames = (seconds as f64 * rate) as u32;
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
        if !frame.is_multiple_of(LOOK_EVERY) {
            continue;
        }
        for (out, &dot) in rgb.as_chunks_mut::<3>().0.iter_mut().zip(nes.picture()) {
            *out = colors[usize::from(dot & 511)];
        }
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
        for (out, &dot) in rgb.as_chunks_mut::<3>().0.iter_mut().zip(nes.picture()) {
            *out = colors[usize::from(dot & 511)];
        }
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
