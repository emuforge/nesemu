//! The nesemu compatibility lab: runs games without a window and with nobody looking (`sweep`),
//! and makes what is published of them (`pack`). See `README.md`.
#![forbid(unsafe_code)]

mod games;
mod record;
mod session;

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use forge_lab::batch::{self, Found};
use forge_lab::data::{self, Movie};
use forge_lab::queue::{self, Ended};
use forge_lab::report::{Outcome, Stage, Who, signature};
use serde::Deserialize;

use record::{COMMIT, Record};

const USAGE: &str = r#"usage:
  nesemu-lab sweep GAME|FOLDER... [--jobs N] [--seconds N] [--again OUTCOME] [--out DIR]
      run the games that are in games.tsv, each in its own process; without
      --again, those this build has not run
  nesemu-lab summary [--out DIR]
      what the runs found, failures grouped by cause
  nesemu-lab vouch FILE --by agent|person [--out DIR]
      notes what was seen of this build's runs. FILE is JSON: {"in-game": [RUN...],
      "playable": {RUN: MOVIE}}. RUN is a run's folder, and MOVIE is as in forge's data::Movie.
      In game needs a proof that the directions work, and somebody who saw in control.jpg
      that they were measured in the game. Playable needs a movie whose ending was seen
  nesemu-lab pack FOLDER --database DIR [--out DIR]
      write what is published of this build's runs to a new folder: a batch for
      results/, its pictures for a release, and titles.json; look at them first

OUTCOME: running relaunched exited fatal boot-error crashed hung
DIR is local/lab unless given. Games are only read, and their files are not
named in it. Only what pack writes is to be shared."#;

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
        "vouch" => read(&["by", "out"]).and_then(|a| vouch(&a)),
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
    if session::measured(folder).is_file() {
        std::fs::remove_file(session::measured(folder)).map_err(|e| e.to_string())?;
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

/// What somebody saw of some runs.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Seen {
    in_game: BTreeSet<String>,
    playable: BTreeMap<String, Movie>,
}

/// Notes what somebody saw. Nothing is written when anything is wrong.
fn vouch(args: &Args) -> Result<(), String> {
    let path = args.one()?;
    let by = match args.options.get("by").map(String::as_str) {
        Some("agent") => Who::Agent,
        Some("person") => Who::Person,
        _ => return Err("--by agent or --by person is needed".into()),
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let seen: Seen = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut records: BTreeMap<String, (PathBuf, Record)> = record::all(&args.out())
        .into_iter()
        .filter(|(_, record)| record.commit == COMMIT)
        .map(|(folder, record)| (format!("{}-{}", record.id, record.release), (folder, record)))
        .collect();
    for name in seen.in_game.iter().chain(seen.playable.keys()) {
        let (_, record) = records.get_mut(name).ok_or_else(|| format!("{name}: no such run"))?;
        record.movie = seen.playable.get(name).cloned();
        if record.movie.is_none() && !record.control.is_some_and(|c| c.proven()) {
            return Err(format!("{name}: nothing proves that its controls work"));
        }
        if record.movie.is_none() && !record.directions {
            return Err(format!("{name}: only A or Start did something, as in a demo"));
        }
        record.vouched = Some(by);
    }
    for name in seen.in_game.iter().chain(seen.playable.keys()) {
        let (folder, record) = &records[name];
        record.write(folder)?;
    }
    println!("in game: {}, playable: {}", seen.in_game.len(), seen.playable.len());
    Ok(())
}

fn summary(out: &Path) {
    let records = record::all(out);
    for stage in Stage::ALL {
        let runs = records.iter().filter(|(_, r)| r.run().stage == stage).count();
        println!("{runs:5}  {}", stage.name());
    }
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
    use forge_lab::picture::Control;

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
    fn what_was_seen_needs_its_evidence_and_is_written_only_when_all_of_it_is_right() {
        let out = std::env::temp_dir().join(format!("nesemu-lab-{}-vouch", std::process::id()));
        let mut names = Vec::new();
        for (n, game) in games::all().into_values().take(3).enumerate() {
            let mut record = Record::new(&game);
            (record.outcome, record.first_picture) = (Outcome::Running, Some(1.0));
            // The controls of the first two were proven, and only the first one's directions.
            record.control =
                (n < 2).then_some(Control { noise: 0.0, left_right: 20.0, idle_input: 20.0 });
            record.directions = n == 0;
            let folder = record.folder(&out);
            std::fs::create_dir_all(&folder).unwrap();
            record.write(&folder).unwrap();
            names.push(format!("{}-{}", record.id, record.release));
        }
        let vouch = |text: String| {
            let file = out.join("seen.json");
            std::fs::write(&file, text).unwrap();
            let (file, out) = (file.display().to_string(), out.display().to_string());
            let list = [&file, "--by", "agent", "--out", &out].map(str::to_owned);
            super::vouch(&Args::read(&list, &["by", "out"])?)
        };
        let stages = || -> Vec<Stage> {
            record::all(&out).iter().map(|(_, record)| record.run().stage).collect()
        };
        let before = stages();
        let [first, second, third] = &names[..] else { panic!("three games") };
        assert!(vouch(format!(r#"{{"in-game": ["{first}", "{second}"]}}"#)).is_err());
        assert!(vouch(r#"{"in-game": ["nothing"]}"#.into()).is_err());
        assert_eq!(stages(), before, "nothing was written");
        let movie = format!(
            r#"{{"sha256": "{}", "frames": 9, "authors": ["Somebody"], "license": "cc-by-4.0",
                "source": "https://example.org/1"}}"#,
            "a".repeat(64)
        );
        vouch(format!(r#"{{"in-game": ["{first}"], "playable": {{"{third}": {movie}}}}}"#))
            .unwrap();
        let mut now = stages();
        now.sort();
        assert_eq!(now, [Stage::Responds, Stage::InGame, Stage::Playable]);
        let _ = std::fs::remove_dir_all(out);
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
