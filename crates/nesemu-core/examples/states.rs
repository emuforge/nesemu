//! Checks savestates on games: `cargo run --release --example states -- GAME.nes...`
//!
//! Each game runs with some buttons. At two points its state is saved, and loaded into a console
//! that was just turned on. Both then have to be the same after each frame: memory, picture and
//! sound. Games are only read. `-` is a game on the standard input, for one that comes out of a
//! zip: `unzip -p GAME.zip '*.nes' | target/release/examples/states -`

use std::io::Read;
use std::process::ExitCode;

use nesemu_core::console;

/// Start now and then, and then right with A.
fn buttons(frame: u32) -> [u8; 2] {
    let start = frame % 120 < 8 && frame < 900;
    [
        if start {
            8
        } else if frame > 500 {
            0x80 | ((frame / 16) & 1) as u8
        } else {
            0
        },
        0,
    ]
}

fn check(game: &[u8]) -> Result<usize, String> {
    let mut old = console::load(game, 0).map_err(|e| format!("not run: {e}"))?;
    let mut size = 0;
    let mut frame = 0;
    for at in [400, 1000] {
        while frame < at {
            old.run_frame(buttons(frame).into());
            frame += 1;
        }
        let state = old.save();
        size = state.len();
        let mut new = console::load(game, 0xff).map_err(|e| e.to_string())?;
        new.load(&state)?;
        for _ in 0..200 {
            old.run_frame(buttons(frame).into());
            new.run_frame(buttons(frame).into());
            if old.ram() != new.ram() {
                return Err(format!("memory differs in frame {frame}, from frame {at}"));
            }
            if old.picture() != new.picture() {
                return Err(format!("the picture differs in frame {frame}, from frame {at}"));
            }
            if old.sound() != new.sound() {
                return Err(format!("the sound differs in frame {frame}, from frame {at}"));
            }
            frame += 1;
        }
        if old.save() != new.save() {
            return Err(format!("the states differ, from frame {at}"));
        }
    }
    Ok(size)
}

fn main() -> ExitCode {
    let (mut same, mut refused, mut largest) = (0, 0, 0);
    let mut failed = Vec::new();
    for path in std::env::args_os().skip(1) {
        let name = path.to_string_lossy().into_owned();
        let game = if name == "-" {
            let mut game = Vec::new();
            std::io::stdin().read_to_end(&mut game).map(|_| game)
        } else {
            std::fs::read(&path)
        };
        match game.map_err(|e| e.to_string()).and_then(|game| check(&game)) {
            Ok(size) => (same, largest) = (same + 1, largest.max(size)),
            Err(e) if e.starts_with("not run: ") => refused += 1,
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    failed.iter().for_each(|failure| println!("FAILED {failure}"));
    println!("same {same} failed {} refused {refused} largest {largest}", failed.len());
    if failed.is_empty() && same > 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
