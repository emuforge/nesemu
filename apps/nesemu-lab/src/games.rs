//! The releases that the lab runs.
//!
//! A game is known by what is in it and not by its file's name, so that everyone's results are
//! about the same releases, and nothing else is run or published.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use forge_app::files;
use forge_lab::data::Title;

/// A line for each release (`games.tsv`).
const LIST: &str = include_str!("../games.tsv");

/// A release of a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The title's id.
    pub id: &'static str,
    /// What tells this release from others.
    pub release: &'static str,
    /// The title's name.
    pub name: &'static str,
    publisher: &'static str,
    aliases: &'static str,
}

impl Game {
    /// What the database has of the title.
    pub fn title(&self) -> Title {
        Title {
            id: self.id.into(),
            name: self.name.into(),
            aliases: self.aliases.split('|').filter(|a| !a.is_empty()).map(Into::into).collect(),
            publisher: self.publisher.into(),
            pictures: true,
            known: Vec::new(),
        }
    }
}

/// Every release, by the SHA-1 of its ROM without the header.
pub fn all() -> BTreeMap<&'static str, Game> {
    let lines = LIST.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(read).collect()
}

fn read(line: &'static str) -> Option<(&'static str, Game)> {
    let mut fields = line.split('\t');
    let mut next = || fields.next();
    let sha1 = next()?;
    let (id, release, name) = (next()?, next()?, next()?);
    Some((sha1, Game { id, release, name, publisher: next()?, aliases: next()? }))
}

/// Reads a game (`.nes`, `.fds`, or `.qd`), and the SHA-1 of its ROM/disk image without the
/// 16-byte iNES/fwNES header. Its file is only read.
pub fn open(path: &Path) -> Result<(Vec<u8>, String), String> {
    let data = files::read_game(path, &["nes", "fds", "qd"])?;
    let body = if data.starts_with(b"NES\x1a") || data.starts_with(b"FDS\x1a") {
        data.get(16..).ok_or("there is no game in it")?
    } else if !data.is_empty() {
        &data
    } else {
        return Err("there is no game in it".into());
    };
    let sha1 = files::game_id(body);
    Ok((data, sha1))
}

/// The files at `path` that could be games: itself, or those in the folder and below.
pub fn find(path: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if !path.is_dir() {
        std::fs::metadata(path).map_err(fail)?;
        found.push(path.to_owned());
        return Ok(());
    }
    for entry in std::fs::read_dir(path).map_err(fail)? {
        let path = entry.map_err(fail)?.path();
        let is_game = path.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case("zip")
                || e.eq_ignore_ascii_case("nes")
                || e.eq_ignore_ascii_case("fds")
                || e.eq_ignore_ascii_case("qd")
        });
        if path.is_dir() || is_game {
            find(&path, found)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_line_is_a_release_of_its_own_and_each_title_is_the_same_in_all_of_its_lines() {
        let lines = LIST.lines().filter(|line| !line.starts_with('#')).count();
        let games = all();
        assert_eq!(games.len(), lines);
        assert!(lines > 2000);
        let word = |s: &str| {
            (1..=64).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let (mut folders, mut titles) = (BTreeSet::new(), BTreeMap::new());
        for (sha1, game) in &games {
            assert!(sha1.len() == 40 && sha1.bytes().all(|b| b.is_ascii_hexdigit()), "{sha1}");
            assert!(word(game.id) && word(game.release), "{game:?}");
            assert!(game.release.ends_with(&sha1[..8]), "{game:?}");
            let folder = format!("{}-{}", game.id, game.release);
            // With a picture's name, it has to be a name that a plain tar takes.
            assert!(folder.len() < 90, "{folder}");
            assert!(folders.insert(folder), "{game:?}");
            let title = game.title();
            assert_eq!(*titles.entry(game.id).or_insert_with(|| title.clone()), title);
        }
    }
}
