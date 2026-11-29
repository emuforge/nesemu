//! Games, and what is kept for them. A game's file is only ever read.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

/// More than any cartridge has.
const LARGEST: u64 = 16 << 20;

/// Reads a game from a `.nes` file, or the first one in a `.zip`.
pub fn read_game(path: &Path) -> Result<Vec<u8>, String> {
    let wrong = |e: &dyn std::fmt::Display| format!("cannot read {}: {e}", path.display());
    let mut file = File::open(path).map_err(|e| wrong(&e))?;
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return read(&mut file).map_err(|e| wrong(&e));
    }
    let mut zip = zip::ZipArchive::new(file).map_err(|e| wrong(&e))?;
    let name = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|name| name.to_ascii_lowercase().ends_with(".nes"))
        .ok_or_else(|| wrong(&"there is no .nes file in it"))?
        .into_owned();
    let mut game = zip.by_name(&name).map_err(|e| wrong(&e))?;
    read(&mut game).map_err(|e| wrong(&e))
}

fn read(from: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    from.take(LARGEST + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LARGEST {
        return Err(io::Error::other("it is too large for a game"));
    }
    Ok(data)
}

/// What identifies a game: the SHA-1 of its file without the header.
pub fn game_id(game: &[u8]) -> String {
    let data = game.get(16..).unwrap_or_default();
    Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Where nesemu keeps its files, unless it is told another place.
pub fn default_data_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(target_os = "windows") {
        var("APPDATA").map(|p| p.join("nesemu"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|p| p.join("Library/Application Support/nesemu"))
    } else {
        var("XDG_DATA_HOME")
            .or_else(|| var("HOME").map(|p| p.join(".local/share")))
            .map(|p| p.join("nesemu"))
    }
}

/// Writes a file so that it is either whole and new, or still the old one.
pub fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(data)?;
    file.sync_all()?;
    fs::rename(&new, path)
}

/// The memory that a game's battery keeps, as a file.
pub struct Battery {
    path: PathBuf,
    written: Vec<u8>,
}

impl Battery {
    /// Opens a game's save. `now` is what the cartridge has, and `load` puts a save into it. A
    /// save that cannot be used is an error, so that it is never written over.
    pub fn open(
        path: PathBuf,
        now: &[u8],
        load: impl FnOnce(&[u8]) -> bool,
    ) -> Result<Self, String> {
        match fs::read(&path) {
            Ok(kept) if load(&kept) => Ok(Self { path, written: kept }),
            Ok(_) => Err(format!(
                "the save {} does not fit this game. Move it away to start without it",
                path.display()
            )),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Ok(Self { path, written: now.to_vec() })
            }
            Err(e) => Err(format!("cannot read the save {}: {e}", path.display())),
        }
    }

    /// Writes the save if it has changed.
    pub fn keep(&mut self, now: &[u8]) {
        if self.written == now {
            return;
        }
        match replace(&self.path, now) {
            Ok(()) => self.written = now.to_vec(),
            Err(e) => eprintln!("nesemu: cannot write the save {}: {e}", self.path.display()),
        }
    }
}

/// Writes a picture as a BMP file, under a name that is not taken.
pub fn screenshot(folder: &Path, size: (usize, usize), rgba: &[u8]) -> io::Result<PathBuf> {
    let (width, height) = size;
    let length = 54 + width * height * 4;
    let mut data = b"BM".to_vec();
    let mut words = |values: &[usize]| {
        values.iter().for_each(|&v| data.extend_from_slice(&(v as u32).to_le_bytes()));
    };
    // The height is negative, as the first line is the top one. Then 1 plane of 32 bits.
    words(&[length, 0, 54, 40, width, height.wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0]);
    data.extend(rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 0xff]));
    fs::create_dir_all(folder)?;
    for n in 1.. {
        let path = folder.join(format!("nesemu-{n:04}.bmp"));
        match File::create_new(&path) {
            Ok(mut file) => return file.write_all(&data).map(|()| path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("nesemu-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_game_is_read_from_a_zip_and_by_itself() {
        let folder = folder("zip");
        let (plain, zipped) = (folder.join("a.nes"), folder.join("a.ZIP"));
        fs::write(&plain, b"a game").unwrap();
        let mut zip = zip::ZipWriter::new(File::create(&zipped).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [("read me.txt", &b"no"[..]), ("A.NES", b"a game")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(read_game(&plain).unwrap(), b"a game");
        assert_eq!(read_game(&zipped).unwrap(), b"a game");
        assert!(read_game(&folder.join("none.nes")).is_err());
    }

    #[test]
    fn a_save_is_the_same_when_it_is_opened_again() {
        let path = folder("same").join("saves/a.sav");
        let mut battery =
            Battery::open(path.clone(), &[0; 4], |_| panic!("there is none")).unwrap();
        battery.keep(&[0; 4]);
        assert!(!path.exists(), "nothing has changed");
        battery.keep(&[1, 2, 3, 4]);
        let mut loaded = Vec::new();
        Battery::open(path, &[0; 4], |kept| {
            loaded = kept.to_vec();
            true
        })
        .unwrap();
        assert_eq!(loaded, [1, 2, 3, 4]);
    }

    #[test]
    fn a_save_that_does_not_fit_is_an_error_and_is_left_alone() {
        let path = folder("fit").join("a.sav");
        fs::write(&path, [9; 3]).unwrap();
        assert!(Battery::open(path.clone(), &[0; 4], |kept| kept.len() == 4).is_err());
        assert_eq!(fs::read(path).unwrap(), [9; 3]);
    }

    #[test]
    fn a_game_has_the_same_id_with_any_header() {
        let (mut a, mut b) = (vec![1; 16], vec![2; 16]);
        a.extend(b"abc");
        b.extend(b"abc");
        assert_eq!(game_id(&a), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(game_id(&a), game_id(&b));
    }

    #[test]
    fn a_screenshot_never_replaces_another() {
        let folder = folder("shot");
        let rgba = [1, 2, 3, 255, 4, 5, 6, 255];
        let first = screenshot(&folder, (2, 1), &rgba).unwrap();
        let second = screenshot(&folder, (2, 1), &rgba).unwrap();
        assert_ne!(first, second);
        let data = fs::read(first).unwrap();
        assert_eq!((data.len(), &data[54..57]), (62, &[3, 2, 1][..]));
    }
}
