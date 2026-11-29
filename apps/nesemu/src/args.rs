//! The command line.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
usage: nesemu GAME [options]

  GAME                a game: a .nes file, or a .zip with one in it
  --fullscreen        start in fullscreen, for this run
  --volume N          0 to 100, for this run
  --data-dir DIR      where saves, screenshots and controls.txt are
  --frames N          end after N frames
  --version, --help

Keys: arrows, X (A), Z (B), Enter (start), Backspace (select)
Gamepad: D-pad or left stick, right button (A), bottom button (B), start, select
The menu changes them, and has all the settings.
  F1, Escape, guide   the menu           F2, F4   save and load a state
  Tab (hold)          fast forward       F6, F7   choose the state's slot
  F11, Alt+Enter      fullscreen         F12      screenshot
States are kept only until nesemu is closed. The game's own saves are kept.
";

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub game: PathBuf,
    pub fullscreen: bool,
    pub volume: Option<u8>,
    pub data_dir: Option<PathBuf>,
    pub frames: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run(Options),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let (mut game, mut plain) = (None, false);
    let mut o = Options {
        game: PathBuf::new(),
        fullscreen: false,
        volume: None,
        data_dir: None,
        frames: None,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let name = arg.to_str().filter(|_| !plain).unwrap_or("").to_owned();
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        match name.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--fullscreen" => o.fullscreen = true,
            "--data-dir" => o.data_dir = Some(value()?.into()),
            "--volume" => {
                o.volume = Some(number(&name, &value()?)?);
                if o.volume > Some(100) {
                    return Err("--volume is from 0 to 100".into());
                }
            }
            "--frames" => o.frames = Some(number(&name, &value()?)?),
            "--" => plain = true,
            n if n.starts_with('-') => return Err(format!("there is no option {n}")),
            _ if game.is_some() => return Err("only one game can be given".into()),
            _ => game = Some(PathBuf::from(arg)),
        }
    }
    o.game = game.ok_or("which game?")?;
    Ok(Command::Run(o))
}

fn number<T: std::str::FromStr>(name: &str, value: &OsString) -> Result<T, String> {
    value.to_str().and_then(|v| v.parse().ok()).ok_or(format!("{name} needs a number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn a_game_and_its_options_can_be_in_any_order() {
        let Ok(Command::Run(o)) = run(&["--volume", "30", "a b.zip", "--fullscreen"]) else {
            panic!()
        };
        assert_eq!((o.game, o.volume, o.fullscreen), ("a b.zip".into(), Some(30), true));
    }

    #[test]
    fn what_is_wrong_is_an_error() {
        for args in
            [&[][..], &["a", "b"], &["a", "--x"], &["a", "--volume", "101"], &["a", "--frames"]]
        {
            assert!(run(args).is_err(), "{args:?}");
        }
        assert!(run(&["--", "--odd.nes"]).is_ok());
    }
}
