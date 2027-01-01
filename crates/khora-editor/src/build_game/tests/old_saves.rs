// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A game started on each of a project's old saves: which they are, what it answers, how it stops.
//!
//! This test binary stands for the game: it starts itself on [`the_game_of_these_tests`] alone.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::Result;
use khora_sdk::saves_tried::{TriedSave, TRY_SAVE_VAR};

use super::TempProject;
use crate::build_game::old_saves::{old_saves_in, try_old_saves, Trial};

/// The variable that tells this binary which game it stands for.
const PART_VAR: &str = "KHORA_TEST_GAME_PART";

/// How long a game may be at a save in the tests where it is not to be stopped.
const AMPLE: Duration = Duration::from_secs(30);

/// How long a game may be at a save in the tests where it is: well over what this binary takes to
/// start.
const SHORT: Duration = Duration::from_secs(3);

/// What the game of these tests does, by the value of [`PART_VAR`].
pub(super) struct Part;

impl Part {
    /// Prints lines of its own around its answer, and ends.
    const TRIES: &'static str = "tries";
    /// Says the folder it runs in, then the files there, as what the save loses.
    const SAYS_WHERE: &'static str = "says where";
    /// Ends in an error on `a.ksave`, and tries the others.
    const STOPS: &'static str = "stops";
    /// Overflows its stack on `a.ksave`, and tries the others.
    const OVERFLOWS: &'static str = "overflows";
    /// Ends well without an answer.
    const KNOWS_NOTHING: &'static str = "knows nothing";
    /// Never answers, printing and writing [`ALIVE`] as it goes.
    const HANGS: &'static str = "hangs";
    /// Prints without end, as fast as it can.
    const FLOODS: &'static str = "floods";
    /// Answers after a little more than [`SHORT`].
    const IS_SLOW: &'static str = "is slow";
    /// Answers, then crashes.
    const ANSWERS_AND_CRASHES: &'static str = "answers and crashes";
    /// Answers, then never ends.
    const ANSWERS_AND_LINGERS: &'static str = "answers and lingers";
    /// Leaves files of its own in its folder, some it may not write again, and answers.
    pub(super) const KEEPS_FILES: &'static str = "keeps files";
    /// Leaves in its folder a link to the one of the saves, and answers.
    pub(super) const LINKS: &'static str = "links";
    /// Writes over a file it was built with, removes another, and answers.
    pub(super) const MEDDLES: &'static str = "meddles";
}

/// The file beside the saves a game that [`Part::HANGS`] writes as long as it runs.
const ALIVE: &str = "alive.txt";

/// Prints, and writes that the game is alive beside `save`, for longer than any test waits.
fn hang(save: &Path) {
    for beat in 0..1_200 {
        println!("still loading");
        let _ = std::fs::write(save.with_file_name(ALIVE), beat.to_string());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Prints for longer than any test waits.
fn flood() {
    let many = "the same warning again\n".repeat(50);
    let started = Instant::now();
    while started.elapsed() < 2 * AMPLE {
        let _ = std::io::stdout().write_all(many.as_bytes());
    }
}

#[expect(
    unconditional_recursion,
    reason = "the game it stands for never ends its call"
)]
fn deeper(depth: u64) -> u64 {
    std::hint::black_box(deeper(std::hint::black_box(depth + 1)) + 1)
}

/// Leaves a settings file, and a folder of logs, one of each read-only.
fn keep_files() {
    std::fs::create_dir("logs").expect("its logs");
    std::fs::write("settings.ron", "(volume: 3)").expect("its settings");
    for file in ["licence.txt", "logs/first.log"] {
        std::fs::write(file, "kept").expect("its file");
        let mut may = std::fs::metadata(file).expect("its file").permissions();
        may.set_readonly(true);
        std::fs::set_permissions(file, may).expect("its own file");
    }
}

/// Makes `slots`, in the folder it runs in, a link to `folder`.
#[cfg(windows)]
fn link_to(folder: &Path) {
    // A junction: making a symbolic link asks for a right most users lack.
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J", "slots"])
        .arg(folder)
        .stdout(std::process::Stdio::null())
        .status();
    assert!(made.expect("cmd runs").success());
}

/// Makes `slots`, in the folder it runs in, a link to `folder`.
#[cfg(unix)]
fn link_to(folder: &Path) {
    std::os::unix::fs::symlink(folder, "slots").expect("its link");
}

/// Returns the files under `folder`, by path in it with `/`, sorted.
fn files_of(folder: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut next = vec![folder.to_path_buf()];
    while let Some(at) = next.pop() {
        for one in std::fs::read_dir(at).expect("its folder") {
            let path = one.expect("a file").path();
            if path.is_dir() {
                next.push(path);
                continue;
            }
            let path = path.strip_prefix(folder).expect("under it");
            files.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    files.sort();
    files
}

/// The game the other tests start: it plays the part its variable says, and is no test without one.
#[test]
fn the_game_of_these_tests() {
    let Ok(part) = std::env::var(PART_VAR) else {
        return;
    };
    let save = PathBuf::from(std::env::var_os(TRY_SAVE_VAR).expect("it is told the save"));
    let name = save.file_name().expect("a file").to_string_lossy();
    let is_first = name == "a.ksave";
    let mut tried = TriedSave {
        name: name.into_owned(),
        ..TriedSave::default()
    };
    // More than a pipe holds: a game must never wait for its reader.
    let own = "a line of the game's own\n".repeat(8_000);
    match part.as_str() {
        Part::TRIES => {
            print!("{own}");
            eprint!("{own}");
        }
        Part::SAYS_WHERE => {
            let here = std::env::current_dir().expect("it runs somewhere");
            tried.lost.push(here.to_string_lossy().into_owned());
            tried.lost.extend(files_of(&here));
        }
        Part::STOPS if is_first => {
            eprintln!("the game is out of its depth");
            std::process::exit(3);
        }
        Part::OVERFLOWS if is_first => {
            std::hint::black_box(deeper(1));
        }
        Part::KNOWS_NOTHING => {
            println!("what is a save?");
            std::process::exit(0);
        }
        Part::HANGS => hang(&save),
        Part::FLOODS => flood(),
        Part::IS_SLOW => std::thread::sleep(SHORT + Duration::from_millis(200)),
        Part::KEEPS_FILES => keep_files(),
        Part::LINKS => link_to(save.parent().expect("it is in a folder")),
        Part::MEDDLES => {
            std::fs::write("runtime.json", "the developer's").expect("its settings");
            std::fs::remove_file("data/index.bin").expect("its index");
        }
        _ => {}
    }
    let out = &mut std::io::stdout();
    tried.write_to(out).expect("it is said");
    match part.as_str() {
        Part::TRIES => print!("{own}"),
        Part::ANSWERS_AND_CRASHES => std::process::abort(),
        Part::ANSWERS_AND_LINGERS => hang(&save),
        _ => {}
    }
    std::process::exit(0);
}

/// Returns the command starting this binary as the game playing `part`.
fn game(part: &str) -> Command {
    let own = module_path!().split_once("::").expect("a crate's module").1;
    let mut command = Command::new(std::env::current_exe().expect("its own path"));
    command
        .args(["--exact", &format!("{own}::the_game_of_these_tests")])
        .arg("--nocapture")
        .env(PART_VAR, part);
    command
}

/// A build staged in `dist`, and a folder of two old saves, `a.ksave` and `b.ksave`.
pub(super) struct Staged(pub(super) TempProject);

impl Staged {
    pub(super) fn new(tag: &str) -> Result<Self> {
        let files: [(&str, &[u8]); 5] = [
            ("dist/game.bin", b"the game"),
            ("dist/runtime.json", b"as it was built"),
            ("dist/data/index.bin", b"its index"),
            ("saves/a.ksave", b"a save"),
            ("saves/b.ksave", b"another"),
        ];
        Ok(Self(TempProject::with(tag, &files)?))
    }

    pub(super) fn dir(&self) -> PathBuf {
        self.0 .0.join("dist")
    }

    pub(super) fn saves(&self) -> PathBuf {
        self.0 .0.join("saves")
    }

    /// Returns what the game playing `part` says of the saves, each in `limit`.
    pub(super) fn trial_in(&self, part: &str, limit: Duration) -> Result<Trial> {
        let saves = old_saves_in(&self.saves())?;
        try_old_saves(&self.dir(), &saves, limit, |_| game(part))
    }

    /// Returns what the game playing `part` says of the saves, given ample time.
    pub(super) fn trial(&self, part: &str) -> Result<Trial> {
        self.trial_in(part, AMPLE)
    }
}

/// Returns the names of the saves `trial` tried, in order.
fn names(trial: &Trial) -> Vec<&str> {
    trial.tried.iter().map(|save| save.name.as_str()).collect()
}

/// Returns why each save of `trial` is refused, in order, once they are found to be the two there.
#[track_caller]
fn refusals(trial: &Trial) -> [Option<&str>; 2] {
    assert_eq!(names(trial), ["a.ksave", "b.ksave"]);
    [0, 1].map(|at| trial.tried[at].refused.as_deref())
}

/// **The old saves are the `.ksave` files of the folder, by name**, whatever the case of their
/// extension; not the other files, nor a folder called like one, nor what is in the folders there.
#[test]
fn the_old_saves_are_the_save_files_of_the_folder_by_name() -> Result<()> {
    let files = [
        "saves/c.ksave",
        "saves/a.ksave",
        "saves/b 1.KSAVE",
        "saves/été.ksave",
        "saves/a-notes.txt",
        "saves/b.ksave.old",
        "saves/ksave",
        "saves/more/d.ksave",
        "saves/folder.ksave/e.ksave",
    ];
    let files = files.map(|file| (file, &b"a file"[..]));
    let project = TempProject::with("old-saves-there", &files)?;
    let folder = project.0.join("saves");

    let saves = old_saves_in(&folder)?;

    let expected = ["a.ksave", "b 1.KSAVE", "c.ksave", "été.ksave"];
    assert_eq!(saves, expected.map(|name| folder.join(name)));
    Ok(())
}

/// **A project without a folder of old saves has none.**
#[test]
fn a_folder_that_is_not_there_holds_no_old_save() -> Result<()> {
    let project = TempProject::with("old-saves-no-folder", &[])?;

    assert!(old_saves_in(&project.0.join("saves"))?.is_empty());
    Ok(())
}

/// **Every save is told of**, in order, whatever the game prints of its own.
#[test]
fn every_save_is_told_of() -> Result<()> {
    let trial = Staged::new("trial-told")?.trial(Part::TRIES)?;

    assert_eq!(refusals(&trial), [None, None]);
    assert!(trial.is_clean());
    Ok(())
}

/// **The game runs in a copy of its build**, which holds all of it, for each save.
#[test]
fn the_game_runs_in_a_copy_of_its_build() -> Result<()> {
    let staged = Staged::new("trial-where")?;
    let saves = old_saves_in(&staged.saves())?;
    let given = std::cell::RefCell::new(Vec::new());

    let trial = try_old_saves(&staged.dir(), &saves, AMPLE, |copy| {
        given.borrow_mut().push(copy.to_path_buf());
        game(Part::SAYS_WHERE)
    })?;

    assert_eq!(refusals(&trial), [None, None]);
    let copies = given.into_inner();
    assert_eq!(copies.len(), 2, "a game started for each save: {copies:?}");
    for (save, copy) in trial.tried.iter().zip(&copies) {
        assert_ne!(copy, &staged.dir());
        let ran_in = Path::new(&save.lost[0]);
        // Gone since: what is compared is the end of the path, however its start is written.
        let of_project = |path: &Path| {
            let root = staged.0 .0.file_name().map(ToOwned::to_owned);
            let parts = path.iter().map(ToOwned::to_owned);
            parts
                .skip_while(move |part| Some(part) != root.as_ref())
                .collect::<PathBuf>()
        };
        assert_eq!(of_project(ran_in), of_project(copy));
        for file in files_of(&staged.dir()) {
            assert!(save.lost.contains(&file), "no {file}: {:?}", save.lost);
        }
    }
    Ok(())
}

/// **A save the game stops on is refused, with the last the game logged**; the next is still tried.
#[test]
fn a_save_the_game_stops_on_is_refused_and_the_next_tried() -> Result<()> {
    let trial = Staged::new("trial-stops")?.trial(Part::STOPS)?;

    let [stopped, tried] = refusals(&trial);
    let stopped = stopped.expect("it got no answer");
    assert!(stopped.contains("out of its depth"), "{stopped}");
    assert_eq!(tried, None);
    assert!(!trial.is_clean());
    Ok(())
}

/// **A save that crashes the game does not hide the next**: its stack overflows on the first.
#[test]
fn a_save_that_crashes_the_game_does_not_hide_the_next() -> Result<()> {
    let trial = Staged::new("trial-overflow")?.trial(Part::OVERFLOWS)?;

    let [crashed, tried] = refusals(&trial);
    assert!(crashed.is_some());
    assert_eq!(tried, None);
    Ok(())
}

/// **A save the game ends well on without an answer is refused.**
#[test]
fn a_save_the_game_gives_no_answer_of_is_refused() -> Result<()> {
    let trial = Staged::new("trial-no-word")?.trial(Part::KNOWS_NOTHING)?;

    assert!(refusals(&trial).iter().all(Option::is_some), "{trial:?}");
    Ok(())
}

/// **A game that does not answer in time is killed**, though it prints, and its save refused.
#[test]
fn a_game_that_does_not_answer_in_time_is_killed() -> Result<()> {
    let staged = Staged::new("trial-silent")?;
    let started = Instant::now();

    let trial = staged.trial_in(Part::HANGS, SHORT)?;

    // Each game would go on for 60 s.
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(refusals(&trial).iter().all(Option::is_some), "{trial:?}");
    let alive = staged.saves().join(ALIVE);
    let last = std::fs::read(&alive)?;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(std::fs::read(&alive)?, last, "the game runs still");
    Ok(())
}

/// **A game that prints without end is stopped well before its time**, and its save refused.
#[test]
fn a_game_that_prints_without_end_is_stopped_before_its_time() -> Result<()> {
    let staged = Staged::new("trial-floods")?;
    let first = [staged.saves().join("a.ksave")];
    let started = Instant::now();

    let trial = try_old_saves(&staged.dir(), &first, 2 * AMPLE, |_| game(Part::FLOODS))?;

    assert!(started.elapsed() < AMPLE);
    assert_eq!(names(&trial), ["a.ksave"]);
    assert!(trial.tried[0].refused.is_some());
    Ok(())
}

/// **Each save has a time of its own**: two that take longer together than one may are both tried.
#[test]
fn each_save_has_a_time_of_its_own() -> Result<()> {
    let staged = Staged::new("trial-slow")?;
    let started = Instant::now();

    let trial = staged.trial_in(Part::IS_SLOW, 2 * SHORT)?;

    assert!(started.elapsed() > 2 * SHORT, "they take longer than that");
    assert_eq!(refusals(&trial), [None, None]);
    Ok(())
}

/// **An answer given stands, however the game ends after**: in a crash, or not before it is killed.
#[test]
fn an_answer_stands_however_the_game_ends_after() -> Result<()> {
    let staged = Staged::new("trial-answers-first")?;
    for part in [Part::ANSWERS_AND_CRASHES, Part::ANSWERS_AND_LINGERS] {
        let trial = staged.trial_in(part, SHORT)?;

        assert_eq!(refusals(&trial), [None, None], "{part}");
    }
    Ok(())
}
