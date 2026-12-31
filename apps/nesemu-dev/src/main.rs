//! Runs the core without a window, for developers: to time it, and to compare two builds frame by
//! frame. forge's `tools/builds.py` uses it (`docs/testing.md`). It only reads games.

#[cfg(feature = "firmware")]
mod compare;

use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use forge_app::files;
use nesemu_core::console::{self, Nes};
use nesemu_core::input::Input;
use nesemu_core::palette;
use nesemu_core::region::Region;

const USAGE: &str = "\
usage: nesemu-dev COMMAND GAME [options]

  run      time for each frame, as JSON, with the last frame's memory (a hash)
  verify   hashes of each frame's memory, picture, sound and state, 8 bytes each, to --out
  core     a hash of each frame's memory and state, but for the sound unit's, to --out. With
           --headless it has to be the same as without
  reload   loads states in the middle, after something else was drawn, and compares what follows
  search   loads a state, runs a frame with each of 8 inputs and saves it, as searches do
  state    the state after frame --at, to --out
  shot     pictures after the frames --at (with commas), to --out-N.ppm
  ram      what is in memory at the end, in hex
  compare  compares our FDS BIOS against --firmware DUMP via forge-firmware (requires --features firmware)
  handoff  compares FDS cold-boot handoff against --firmware DUMP (requires --features firmware)
  bootcheck checks whether an FDS game boots and draws a non-blank picture

  --movie FILE    what tools/movies/convert.py makes: 16 bytes for each frame
  --random N      N frames with buttons that look random, and are the same each time
  --press A-B:N   holds these buttons (a number, bit 0 is A) from frame A to before frame B,
                  more than once with commas. It needs --frames
  --frames N      how many frames (default: those of the movie)
  --after N       more frames without buttons
  --region KIND   ntsc, pal or dendy (default: what the header says)
  --fast-load     FDS fast disk loading
  --auto-flip     FDS automatic side flipping for unattended runs
  --firmware FILE 8 KiB FDS BIOS dump for compare / handoff (developer's own console)
  --detail N      print first N differing calls in compare
  --only HEX      compare only calls to this hex address
  --watch HEX     watch 8 bytes of RAM at this hex address in compare
  --headless      without a picture or sound
  --times N       run this often (default 1)

It ends with status 3 when the core refuses the game.
";

/// The input of each frame, and how many there are.
struct Play {
    movie: Vec<u8>,
    random: bool,
    presses: Vec<(usize, usize, u8)>,
    frames: usize,
}

impl Play {
    fn step(&self, nes: &mut dyn Nes, frame: usize) {
        let mut input = Input { aim: Some((0, 0)), ..Input::default() };
        if self.random {
            input = random(frame);
        } else if let Some(now) = self.movie.as_chunks::<16>().0.get(frame) {
            if now[0] & 1 != 0 {
                nes.reset();
            }
            input.pads = [now[1], now[2], now[3], now[4]];
            input.aim = Some((now[5], now[6]));
            input.trigger = now[7] != 0;
            input.mat = u16::from_le_bytes([now[8], now[9]]);
        }
        for &(from, to, buttons) in &self.presses {
            if (from..to).contains(&frame) {
                input.pads[0] |= buttons;
            }
        }
        nes.run_frame(input);
    }
}

/// Start at first, and then buttons that are held for 8 frames, and the light gun.
fn random(frame: usize) -> Input {
    let h = hash(7, &((frame / 8) as u64).to_le_bytes());
    let pad = |h: u64| if h & 3 == 0 { 0 } else { (h >> 8 & h >> 16) as u8 };
    let start = if frame % 60 < 4 { 8 } else { 0 };
    let first = if frame < 900 { start } else { pad(h) };
    Input {
        pads: [first, pad(h >> 24), 0, 0],
        aim: Some((h as u8, (h >> 40) as u8)),
        trigger: h >> 50 & 3 == 0,
        ..Input::default()
    }
}

/// A quick hash. It only tells whether something is the same.
fn hash(mut h: u64, data: &[u8]) -> u64 {
    let (words, rest) = data.as_chunks::<8>();
    for word in words {
        h = (h ^ u64::from_le_bytes(*word)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    }
    rest.iter().fold(h, |h, &byte| (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// Seconds that this thread ran for, without the time when others had the CPU. Where the system
/// does not say that, it is the time that passed.
fn cpu(start: Instant) -> f64 {
    let ran = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let ran = ran.and_then(|text| text.split(' ').next()?.parse::<f64>().ok());
    ran.map_or_else(|| start.elapsed().as_secs_f64(), |ns| ns / 1e9)
}

/// The sections of a state, with their names, but for the sound unit's.
fn without_sound(state: &[u8]) -> Result<Vec<&[u8]>, String> {
    let (mut left, mut sections) = (state, vec![]);
    while !left.is_empty() {
        let size = left.get(8..16).and_then(|size| size.try_into().ok()).map(u64::from_le_bytes);
        let end = size.and_then(|size| usize::try_from(size).ok()?.checked_add(16));
        let (section, rest) =
            end.and_then(|end| left.split_at_checked(end)).ok_or("the state is damaged")?;
        if !section.starts_with(b"APU ") {
            sections.push(section);
        }
        left = rest;
    }
    Ok(sections)
}

fn run(args: &[String]) -> Result<(), String> {
    let get = |name: &str| {
        let at = args.iter().position(|arg| arg == name)?;
        args.get(at + 1).map(String::as_str)
    };
    let number = |name: &str, otherwise: usize| {
        get(name).map_or(Ok(otherwise), |n| n.parse().map_err(|_| format!("{name} {n}?")))
    };
    let [command, game, ..] = args else { return Err(USAGE.into()) };
    if (cfg!(feature = "shadow") || cfg!(feature = "firmware"))
        && matches!(command.as_str(), "run" | "search")
    {
        return Err("this build has a developer switch, so its times mean nothing".into());
    }
    let game = files::read_game(Path::new(game), &["nes", "fds", "qd"])?;
    let region = match get("--region") {
        None => None,
        Some("ntsc") => Some(Region::Ntsc),
        Some("pal") => Some(Region::Pal),
        Some("dendy") => Some(Region::Dendy),
        Some(other) => return Err(format!("--region {other}?")),
    };
    let movie = get("--movie").map_or(Ok(vec![]), std::fs::read).map_err(|e| e.to_string())?;
    if !movie.len().is_multiple_of(16) || movie.as_chunks::<16>().0.iter().any(|frame| frame[0] > 1)
    {
        return Err("this movie is damaged, or turns the console off and on".into());
    }
    let mut presses = vec![];
    for press in get("--press").into_iter().flat_map(|all| all.split(',')) {
        let parts = || {
            let (frames, buttons) = press.split_once(':')?;
            let (from, to) = frames.split_once('-')?;
            Some((from.parse().ok()?, to.parse().ok()?, buttons.parse().ok()?))
        };
        presses.push(parts().ok_or_else(|| format!("--press {press}?"))?);
    }
    let random = number("--random", 0)?;
    let frames = number("--frames", if random > 0 { random } else { movie.len() / 16 })?;
    let frames = frames + number("--after", 0)?;
    let play = Play { movie, random: random > 0, presses, frames };
    let out = || get("--out").ok_or("--out is needed");
    let save = |name: &str, data: &[u8]| std::fs::write(name, data).map_err(|e| e.to_string());
    let headless = args.iter().any(|arg| arg == "--headless");
    let fast_load = args.iter().any(|arg| arg == "--fast-load");
    let auto_flip = args.iter().any(|arg| arg == "--auto-flip");
    let new = || {
        let mut nes = console::load_in(&game, 0, region).map_err(|e| format!("refused: {e}"))?;
        nes.set_headless(headless);
        nes.set_fds_fast_loading(fast_load);
        nes.set_fds_auto_flip(auto_flip);
        Ok::<_, String>(nes)
    };
    match command.as_str() {
        "run" => {
            for _ in 0..number("--times", 1)? {
                let mut nes = new()?;
                let start = Instant::now();
                let before = cpu(start);
                (0..frames).for_each(|frame| play.step(&mut *nes, frame));
                let us = (cpu(start) - before) * 1e6 / frames.max(1) as f64;
                let ram = hash(1, nes.ram());
                println!("{{\"frames\":{frames},\"us\":{us:.2},\"ram\":\"{ram:016x}\"}}");
            }
        }
        "verify" | "core" => {
            let file = std::fs::File::create(out()?).map_err(|e| e.to_string())?;
            let (mut file, mut nes) = (BufWriter::new(file), new()?);
            for frame in 0..frames {
                play.step(&mut *nes, frame);
                let state = nes.save();
                let hashes = if command == "core" {
                    let sections = without_sound(&state)?;
                    vec![sections.iter().fold(hash(1, nes.ram()), |h, section| hash(h, section))]
                } else {
                    let picture: Vec<u8> =
                        nes.picture().iter().flat_map(|dot| dot.to_le_bytes()).collect();
                    let sound: Vec<u8> =
                        nes.sound().iter().flat_map(|sample| sample.to_le_bytes()).collect();
                    [nes.ram(), &picture[..], &sound[..], &state[..]].map(|d| hash(1, d)).into()
                };
                for h in hashes {
                    file.write_all(&h.to_le_bytes()).map_err(|e| e.to_string())?;
                }
            }
            file.flush().map_err(|e| e.to_string())?;
            println!("{frames} frames");
        }
        "reload" => println!("{} frames after loading were the same", reload(&play, &new)?),
        "search" => search(&play, number("--times", 20)?, new()?)?,
        "state" => {
            let mut nes = new()?;
            (0..=number("--at", 0)?).for_each(|frame| play.step(&mut *nes, frame));
            save(out()?, &nes.save())?;
        }
        "shot" => {
            let at = get("--at").unwrap_or("0").split(',').map(str::parse);
            let at = at.collect::<Result<Vec<usize>, _>>().map_err(|e| format!("--at: {e}"))?;
            let mut nes = new()?;
            let colors = palette::colors(nes.region());
            for frame in 0..=at.iter().copied().max().unwrap_or(0) {
                play.step(&mut *nes, frame);
                if at.contains(&frame) {
                    let mut picture = b"P6 256 240 255\n".to_vec();
                    let dots = nes.picture().iter().map(|&dot| colors[usize::from(dot & 511)]);
                    picture.extend(dots.flatten());
                    save(&format!("{}-{frame:06}.ppm", out()?), &picture)?;
                }
            }
        }
        "ram" => {
            let mut nes = new()?;
            (0..frames).for_each(|frame| play.step(&mut *nes, frame));
            let hex = nes.ram().iter().fold(String::new(), |mut text, byte| {
                let _ = write!(text, "{byte:02x}");
                text
            });
            println!("{hex}");
        }
        "bootcheck" => {
            let mut nes = new()?;
            let total = if frames > 0 { frames } else { 600 };
            for frame in 0..total {
                if play.presses.is_empty() && play.movie.is_empty() && !play.random {
                    let start = if frame >= 180 && frame % 90 < 4 { 0x08 } else { 0 };
                    nes.run_frame(Input::from([start, 0]));
                } else {
                    play.step(&mut *nes, frame);
                }
            }
            let mut colors = std::collections::BTreeSet::new();
            for &dot in nes.picture() {
                colors.insert(dot);
            }
            let ram = nes.ram();
            println!(
                "frames={total} jammed={} colors={} reset_sig={:02X}{:02X} nmi_mode={:02X} irq_mode={:02X} sides={}",
                nes.is_jammed(),
                colors.len(),
                ram[0x102],
                ram[0x103],
                ram[0x100],
                ram[0x101],
                nes.fds_side_count()
            );
        }
        #[cfg(feature = "firmware")]
        "compare" => {
            let fw_path = get("--firmware").ok_or("--firmware PATH is needed for compare")?;
            let fw_bytes = std::fs::read(fw_path).map_err(|e| format!("{fw_path}: {e}"))?;
            let fw: [u8; 0x2000] = fw_bytes
                .try_into()
                .map_err(|_| format!("{fw_path}: expected 8192-byte FDS BIOS dump"))?;
            let compare_frames = if frames > 0 { frames } else { 1200 };
            let detail = number("--detail", 0)?;
            let only = get("--only")
                .map(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16))
                .transpose()
                .map_err(|e| format!("--only: {e}"))?;
            let watch = get("--watch")
                .map(|s| {
                    u32::from_str_radix(s.trim_start_matches("0x"), 16)
                        .map(|addr| ("ram".to_string(), addr))
                })
                .transpose()
                .map_err(|e| format!("--watch: {e}"))?;
            compare::run_compare(
                &game,
                &fw,
                compare_frames,
                detail,
                only,
                watch,
                &play.presses,
                fast_load,
                auto_flip,
            )?;
        }
        #[cfg(feature = "firmware")]
        "handoff" => {
            let fw_path = get("--firmware").ok_or("--firmware PATH is needed for handoff")?;
            let fw_bytes = std::fs::read(fw_path).map_err(|e| format!("{fw_path}: {e}"))?;
            let fw: [u8; 0x2000] = fw_bytes
                .try_into()
                .map_err(|_| format!("{fw_path}: expected 8192-byte FDS BIOS dump"))?;
            let max_frames = if frames > 0 { frames } else { 900 };
            compare::run_handoff(&game, &fw, max_frames, fast_load)?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

type New<'a> = dyn Fn() -> Result<Box<dyn Nes>, String> + 'a;

/// Goes back to a state in a console that has since drawn something else, also without a picture,
/// and compares it with one that never did. Says how many frames were compared.
fn reload(play: &Play, new: &New<'_>) -> Result<usize, String> {
    let (mut old, mut other) = (new()?, new()?);
    let (mut frame, mut checked) = (0, 0);
    while frame < play.frames {
        play.step(&mut *old, frame);
        frame += 1;
        if frame < 400 || frame % 500 != 400 {
            continue;
        }
        let mut state = old.save();
        other.set_headless(frame % 1000 < 500);
        (frame..(frame + 90).min(play.frames)).for_each(|f| play.step(&mut *other, f));
        other.set_headless(false);
        if frame % 1500 == 400 {
            other.load(&state)?
        } else {
            other.load_own(&mut state)?
        }
        for f in frame..(frame + 60).min(play.frames) {
            play.step(&mut *old, f);
            play.step(&mut *other, f);
            let same = old.picture() == other.picture() && old.sound() == other.sound();
            if !same || old.ram() != other.ram() {
                return Err(format!("frame {f} differs, after the state of frame {frame}"));
            }
            checked += 1;
        }
        frame = (frame + 60).min(play.frames);
    }
    Ok(checked)
}

/// What a search does with states from along the game: load one, run a frame, save it.
fn search(play: &Play, times: usize, mut nes: Box<dyn Nes>) -> Result<(), String> {
    let mut states = vec![];
    for frame in 0..play.frames {
        play.step(&mut *nes, frame);
        if frame > 600 && frame % 400 == 0 {
            states.push(nes.save());
        }
    }
    let (mut kept, mut h, mut tries) = (vec![], 1, 0u32);
    let start = Instant::now();
    let before = cpu(start);
    for _ in 0..times {
        for state in &mut states {
            for buttons in [0, 1, 0x40, 0x80, 0x41, 0x81, 0x10, 0x20] {
                nes.load_own(state)?;
                nes.run_frame(Input::from([buttons, 0]));
                h = hash(h, nes.ram());
                nes.save_to(&mut kept);
                tries += 1;
            }
        }
    }
    let seconds = cpu(start) - before;
    let (count, bytes) = (states.len(), kept.len());
    let rate = f64::from(tries) / seconds.max(1e-9);
    println!("{{\"states\":{count},\"bytes\":{bytes},\"per_s\":{rate:.0},\"ram\":\"{h:016x}\"}}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("-h" | "--help" | "help")) {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nesemu-dev: {e}");
            if e.starts_with("refused: ") { ExitCode::from(3) } else { ExitCode::FAILURE }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_without_its_sound_has_all_other_sections() {
        let section = |tag: &[u8; 4], data: &[u8]| {
            let size = (data.len() as u64).to_le_bytes();
            [&tag[..], &[0; 4], &size, data].concat()
        };
        let [cpu, apu, cart] =
            [section(b"CPU ", &[1, 2]), section(b"APU ", &[3]), section(b"CART", &[])];
        let state = [&cpu[..], &apu, &cart].concat();
        assert_eq!(without_sound(&state).unwrap(), [&cpu[..], &cart]);
        assert!(without_sound(&state[..20]).is_err());
    }

    #[test]
    fn random_buttons_are_the_same_each_time_and_not_always_the_same() {
        assert_eq!(random(1234), random(1234));
        assert!(
            (1000..1400).map(|frame| random(frame).pads[0]).any(|pad| pad != random(1000).pads[0])
        );
    }
}
