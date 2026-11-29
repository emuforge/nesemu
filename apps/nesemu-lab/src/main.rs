//! The nesemu compatibility lab: runs games without a window and with nobody looking (`sweep`),
//! and makes what is published of them (`pack`). See `README.md`.
#![forbid(unsafe_code)]

mod games;
mod record;
mod session;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use forge_lab::batch::{self, Found};
use forge_lab::data;
use forge_lab::queue::{self, Ended};
use forge_lab::report::{Outcome, signature};
use nesemu_core::board::Cartridge;

use record::{COMMIT, Record};

const USAGE: &str = "usage:
  nesemu-lab sweep GAME|FOLDER... [--jobs N] [--seconds N] [--again OUTCOME] [--out DIR]
      run the games that are in games.tsv, each in its own process; without
      --again, those this build has not run
  nesemu-lab summary [--out DIR]
      what the runs found, failures grouped by cause
  nesemu-lab pack FOLDER --database DIR [--out DIR]
      write what is published of this build's runs to a new folder: a batch for
      results/, its pictures for a release, and titles.json; look at them first

OUTCOME: running relaunched exited fatal boot-error crashed hung
DIR is local/lab unless given. Games are only read, and their files are not
named in it. Only what pack writes is to be shared.";

/// The console, as forge names it.
const SYSTEM: &str = "nes";
/// How long a run's process can take, for each second of the console's. It is much faster than
/// the console.
const LIMIT: u64 = 3;
/// The longest a sweep runs one game, in the console's seconds.
const LONGEST: u64 = 3600;

/// The command line after the command's name.
struct Args {
    plain: Vec<String>,
    options: BTreeMap<String, String>,
}

impl Args {
    /// Reads `args`, whose options are among `known` and take a value each.
    fn read(args: &[String], known: &[&str]) -> Result<Self, String> {
        let (mut plain, mut options) = (Vec::new(), BTreeMap::new());
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.strip_prefix("--") {
                None => plain.push(arg.clone()),
                Some(name) if known.contains(&name) => {
                    let value = args.next().ok_or_else(|| format!("--{name} needs a value"))?;
                    options.insert(name.to_owned(), value.clone());
                }
                Some(name) => return Err(format!("unknown option --{name}")),
            }
        }
        Ok(Self { plain, options })
    }

    fn number(&self, name: &str, default: u64, most: u64) -> Result<u64, String> {
        let Some(text) = self.options.get(name) else { return Ok(default) };
        let number = text.parse().ok().filter(|n| (1..=most).contains(n));
        number.ok_or_else(|| format!("--{name} is a number from 1 to {most}"))
    }

    fn out(&self) -> PathBuf {
        self.options.get("out").map_or_else(|| PathBuf::from("local/lab"), PathBuf::from)
    }

    fn one(&self) -> Result<&Path, String> {
        match &self.plain[..] {
            [one] => Ok(Path::new(one)),
            _ => Err("one path is needed".into()),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let read = |known: &[&str]| Args::read(rest, known);
    let result = match command.as_str() {
        "sweep" => read(&["jobs", "seconds", "again", "out"]).and_then(|a| sweep(&a)),
        "sweep-one" => read(&["seconds", "out"]).and_then(|a| sweep_one(&a)),
        "summary" => read(&["out"]).map(|a| summary(&a.out())),
        "pack" => read(&["database", "out"]).and_then(|a| pack(&a)),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}; see nesemu-lab help")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("nesemu-lab: {why}");
            ExitCode::FAILURE
        }
    }
}

/// A game's data and its record, if the lab runs it. Every way to run one comes through here.
fn known(
    path: &Path,
    list: &BTreeMap<&'static str, games::Game>,
) -> Result<(Vec<u8>, Record), &'static str> {
    let (data, sha1) = games::open(path).map_err(|_| "cannot be read")?;
    let game = list.get(&*sha1).ok_or("not in games.tsv")?;
    if data::is_blocked(SYSTEM, game.id) {
        return Err("not run by any lab (forge's data::BLOCKED)");
    }
    if Cartridge::read(&data).is_ok_and(|c| c.pal_only) {
        return Err("only for PAL or Dendy, which are not emulated yet");
    }
    Ok((data, Record::new(game)))
}

fn sweep(args: &Args) -> Result<(), String> {
    let jobs = args.number("jobs", 4, 256)? as usize;
    let seconds = args.number("seconds", 60, LONGEST)?;
    let again = args.options.get("again").map(|name| {
        let outcome = Outcome::ALL.into_iter().find(|o| o.name() == name);
        outcome.ok_or_else(|| format!("{name} is no outcome; see nesemu-lab help"))
    });
    let again = again.transpose()?;
    let out = args.out();
    let mut paths = Vec::new();
    for path in &args.plain {
        games::find(Path::new(path), &mut paths)?;
    }
    paths.sort();
    if paths.is_empty() {
        return Err("no games; name some, or folders of them".into());
    }
    println!("{} files to look at", paths.len());
    let (list, found) = (games::all(), std::sync::Mutex::new(Vec::new()));
    queue::each(paths, jobs, |path| {
        let record = known(&path, &list).map(|(_, record)| record);
        found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((path, record));
    });
    let mut found = found.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    let (mut work, mut left_out) = (BTreeMap::new(), BTreeMap::<&str, usize>::new());
    for (path, record) in found {
        match record {
            Err(why) => *left_out.entry(why).or_default() += 1,
            Ok(record) => {
                let folder = record.folder(&out);
                if let Entry::Vacant(entry) = work.entry(folder) {
                    entry.insert((path, record));
                } else {
                    *left_out.entry("the same release again").or_default() += 1;
                }
            }
        }
    }
    for (why, files) in left_out {
        println!("left out: {files:5}  {why}");
    }
    let releases = work.len();
    work.retain(|folder, (_, record)| {
        let before = Record::read(folder).ok();
        match again {
            Some(outcome) => before.is_some_and(|r| r.outcome == outcome),
            None => before.is_none_or(|r| r.commit != record.commit),
        }
    });
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let (total, done) = (work.len(), AtomicUsize::new(0));
    println!("{total} of {releases} releases to run, {jobs} at a time, {seconds} s each");
    queue::each(work.into_iter().collect(), jobs, |(folder, (path, record))| {
        let result = sweep_game(&program, &path, record, &folder, seconds);
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        match result {
            Ok(r) if r.outcome == Outcome::Running && r.first_picture.is_some() => {}
            Ok(r) => {
                println!(
                    "[{n}/{total}] {} ({}): {} {}",
                    r.name,
                    r.release,
                    r.outcome.name(),
                    r.why
                );
            }
            Err(why) => eprintln!("[{n}/{total}] {}: {why}", folder.display()),
        }
    });
    summary(&out);
    Ok(())
}

/// Runs one game in its own process and gives its record, which is the process's own unless that
/// failed. Only the files of an earlier run are replaced.
fn sweep_game(
    program: &Path,
    game: &Path,
    record: Record,
    folder: &Path,
    seconds: u64,
) -> Result<Record, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    for old in session::scenes(folder) {
        std::fs::remove_file(old).map_err(|e| e.to_string())?;
    }
    record.write(folder)?;
    let mut command = Command::new(program);
    command
        .arg("sweep-one")
        .arg(game)
        .args(["--seconds", &seconds.to_string(), "--out"])
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let limit = Duration::from_secs(30 + LIMIT * seconds);
    let ended = queue::supervise(&mut command, limit).map_err(|e| e.to_string())?;
    let mut record = Record::read(folder)?;
    record.outcome = match ended {
        Ended::Done => return Ok(record),
        Ended::Crashed => Outcome::Crashed,
        Ended::TimedOut => Outcome::Hung,
    };
    record.write(folder)?;
    Ok(record)
}

/// What `sweep` runs in a process of its own, with the run's folder as `--out`.
fn sweep_one(args: &Args) -> Result<(), String> {
    let folder = args.out();
    let (game, mut record) = known(args.one()?, &games::all())?;
    session::play(&game, args.number("seconds", 60, LONGEST)?, &folder, &mut record)?;
    record.write(&folder)
}

fn summary(out: &Path) {
    let records = record::all(out);
    let pictures = records.iter().filter(|(_, r)| r.first_picture.is_some()).count();
    let mut causes: BTreeMap<(&str, String), Vec<&str>> = BTreeMap::new();
    for (_, r) in &records {
        let why = match (r.outcome, r.first_picture) {
            (Outcome::Running, Some(_)) => continue,
            (Outcome::Running, None) => "without a picture".to_owned(),
            _ => signature(&r.why),
        };
        causes.entry((r.outcome.name(), why)).or_default().push(&r.name);
    }
    println!("{} releases in {}, {pictures} with a picture", records.len(), out.display());
    let mut causes: Vec<_> = causes.into_iter().collect();
    causes.sort_by_key(|(_, names)| std::cmp::Reverse(names.len()));
    for ((outcome, why), names) in causes {
        let some = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
        println!("{:5}  {outcome} {why} ({some})", names.len());
    }
}

fn pack(args: &Args) -> Result<(), String> {
    let to = args.one()?;
    let database = args.options.get("database").ok_or("--database is needed")?;
    let database = data::load(Path::new(database)).map_err(|wrong| wrong.join("\n"))?;
    let mut titles = database.titles;
    let list: BTreeMap<_, _> = games::all().into_values().map(|g| (g.id, g)).collect();
    let (mut found, mut other) = (Vec::new(), 0);
    for (folder, record) in record::all(&args.out()) {
        let game = list.get(&*record.id);
        let Some(game) =
            game.filter(|g| record.commit == COMMIT && !data::is_blocked(SYSTEM, g.id))
        else {
            other += 1;
            continue;
        };
        let title = titles.entry(record.id.clone()).or_insert_with(|| game.title());
        let pictures = if title.pictures { session::scenes(&folder) } else { Vec::new() };
        let pictures = pictures[data::chosen(pictures.len())].to_vec();
        found.push(Found { run: record.run(), pictures });
    }
    let (emulator, repository) = ("nesemu", "emuforge/nesemu-compatibility");
    // Nothing is drawn by a graphics processor.
    let batch = batch::write(to, emulator, repository, COMMIT, batch::host("not used"), found)?;
    let lines: Result<Vec<_>, _> = titles.values().map(serde_json::to_string).collect();
    let text = format!("[\n{}\n]\n", lines.map_err(|e| e.to_string())?.join(",\n"));
    let path = to.join("titles.json");
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "{}: {} runs, {:.1} MB of pictures, {} titles; {other} records of other builds left out",
        to.join(&batch.id).display(),
        batch.runs.len(),
        batch.media.map_or(0.0, |m| m.bytes as f64 / 1e6),
        titles.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_that_is_not_in_the_list_is_not_run() {
        let dir = std::env::temp_dir().join(format!("nesemu-lab-{}-unknown", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Super Mario Bros. (World).nes");
        std::fs::write(&path, [b"NES\x1a\x01\x01".as_slice(), &[0; 0x6010]].concat()).unwrap();
        assert_eq!(known(&path, &games::all()).unwrap_err(), "not in games.tsv");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unknown_option_or_a_number_out_of_range_is_refused() {
        let args = |list: &[&str]| {
            Args::read(&list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(), &["jobs"])
        };
        assert!(args(&["--job", "1"]).is_err() && args(&["--jobs"]).is_err());
        assert_eq!(args(&["x", "--jobs", "3"]).unwrap().number("jobs", 1, 9), Ok(3));
        assert!(args(&["--jobs", "0"]).unwrap().number("jobs", 1, 9).is_err());
    }
}
