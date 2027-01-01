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

//! Old saves tried by the game a build staged, before the build takes the place of the previous one.
//!
//! See the book: reference/editor.md, "09 — Build Game".

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use khora_sdk::saves_tried::{TriedSave, TRY_SAVE_VAR};
use khora_sdk::trust::FileGuard;

/// The folder of a project that holds saves of its former versions.
const FOLDER: &str = "saves";

/// The extension of the files tried.
const EXTENSION: &str = "ksave";

/// The field of `project.json` that lets a build through though a save is refused.
const ALLOWED: &str = "allow_refused_saves";

/// How long a game may be at one save before it is taken for stuck.
const LIMIT: Duration = Duration::from_secs(120);

/// How often a game that tries a save is looked at.
const POLL: Duration = Duration::from_millis(20);

/// The most a game may print on one output while it tries a save, in bytes.
const MOST_PRINTED: u64 = 64 << 20;

/// The folder a trial is made in, in the build it tries.
const TRIAL: &str = "khora-trial";

/// How much of the end of a game's log is looked at for its last lines, in bytes.
const LOG_END: u64 = 16 << 10;

/// How many of its last lines a game that stopped is told with.
const LAST_LINES: usize = 3;

/// What a built game said of a project's old saves, in order; nothing for a project without any.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Trial {
    pub(super) tried: Vec<TriedSave>,
}

impl Trial {
    /// Returns whether no save has anything to look at.
    pub(crate) fn is_clean(&self) -> bool {
        self.tried.iter().all(TriedSave::is_clean)
    }

    /// Returns what a build's result line says of it, after a comma; what is refused is told whole.
    pub(super) fn summary(&self) -> String {
        let count = match self.tried.len() {
            0 => return String::new(),
            1 => "1 old save".to_owned(),
            many => format!("{many} old saves"),
        };
        let counted = |what: &str, is_so: fn(&TriedSave) -> bool| {
            let those = self.tried.iter().filter(|save| is_so(save)).count();
            (those > 0).then(|| format!("{those} {what}"))
        };
        let kinds = [
            counted("refused", |save| save.refused.is_some()),
            counted("losing something", |save| !save.lost.is_empty()),
            counted("in conflict", |save| !save.conflicts.is_empty()),
            counted("to check", |save| !save.to_check.is_empty()),
        ];
        let kinds: Vec<String> = kinds.into_iter().flatten().collect();
        let kinds = match kinds.is_empty() {
            true => String::new(),
            false => format!(" ({})", kinds.join(", ")),
        };
        let refusals: String = (self.refusals().iter())
            .map(|refusal| format!("; {refusal}"))
            .collect();
        format!(", {count} tried{kinds}{refusals}")
    }

    /// Returns each save refused, with why.
    fn refusals(&self) -> Vec<String> {
        let refused = |save: &TriedSave| {
            let why = save.refused.as_ref()?;
            Some(format!("{} is refused: {why}", save.name))
        };
        self.tried.iter().filter_map(refused).collect()
    }

    /// Logs what each save has to look at, one line a save.
    fn log(&self) {
        for save in self.tried.iter().filter(|save| !save.is_clean()) {
            let mut said = Vec::new();
            said.extend(save.refused.iter().map(|why| format!("refused: {why}")));
            for (what, found) in [
                ("lost", &save.lost),
                ("in conflict", &save.conflicts),
                ("to check", &save.to_check),
            ] {
                said.extend(found.iter().map(|found| format!("{what}: {found}")));
            }
            let level = match save.refused {
                Some(_) => log::Level::Error,
                None => log::Level::Warn,
            };
            let (name, said) = (&save.name, said.join("; "));
            log::log!(level, "Build Game: old save {name}: {said}");
        }
    }
}

/// Has the game at `binary`, staged in `staged`, try the old saves of the project `project` guards.
///
/// The game is not started when the project holds none.
///
/// # Errors
///
/// When a save is refused, unless the project's `project.json` allows it; when the game cannot be
/// started, or the folder of saves cannot be read.
pub(super) fn try_those_of(project: &FileGuard, binary: &Path, staged: &Path) -> Result<Trial> {
    let folder = project.root().join(FOLDER);
    let saves = old_saves_in(&folder);
    let saves = saves.with_context(|| format!("{} cannot be read", folder.display()))?;
    if saves.is_empty() {
        return Ok(Trial::default());
    }
    log::info!("Build Game: trying {} old save(s)", saves.len());
    let binary = binary.strip_prefix(staged).unwrap_or(binary);
    let trial = try_old_saves(staged, &saves, LIMIT, |copy| {
        Command::new(copy.join(binary))
    })?;
    trial.log();
    let refusals = trial.refusals();
    if !refusals.is_empty() && !is_refusal_allowed(project) {
        bail!(
            "{} (take the save out of `{FOLDER}/`, or set `\"{ALLOWED}\": true` in project.json, \
             to build all the same)",
            refusals.join("; ")
        );
    }
    Ok(trial)
}

/// Returns the old saves `folder` holds, in the order of their names; none when there is no such folder.
///
/// Those of the folders in it are not among them.
///
/// # Errors
///
/// When the folder is there and cannot be read.
pub(super) fn old_saves_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let listed = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        listed => listed?,
    };
    let mut saves = Vec::new();
    for entry in listed {
        let path = entry?.path();
        let is_save = (path.extension()).is_some_and(|it| it.eq_ignore_ascii_case(EXTENSION));
        if is_save && path.is_file() {
            saves.push(path);
        }
    }
    saves.sort();
    Ok(saves)
}

/// Returns whether the project `project` guards is built though an old save is refused.
fn is_refusal_allowed(project: &FileGuard) -> bool {
    let json = crate::project_identity::read_project_json(project);
    let allowed = json.as_ref().and_then(|json| json.get(ALLOWED));
    allowed.is_some_and(|allowed| {
        allowed.as_bool().unwrap_or_else(|| {
            log::warn!("project.json: `{ALLOWED}` is ignored: it is neither true nor false");
            false
        })
    })
}

/// Has the game staged in `staged` try each of `saves`, a game started for each.
///
/// They run in a copy of `staged`, removed after: whatever they do beside them, `staged` stays as
/// it was. `game` returns the command that starts one, given the folder of that copy. A game that
/// does not answer, `limit` passed or not, has its save told as refused.
///
/// # Errors
///
/// When a game cannot be started or waited for, or the copy cannot be made or removed.
pub(super) fn try_old_saves(
    staged: &Path,
    saves: &[PathBuf],
    limit: Duration,
    game: impl Fn(&Path) -> Command,
) -> Result<Trial> {
    // The games run elsewhere: a relative path would lead them astray.
    let trial = std::path::absolute(staged)?.join(TRIAL);
    let tried = try_in(&trial, staged, saves, limit, game);
    let removed = match std::fs::remove_dir_all(&trial) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    // What went wrong first is what is told.
    let tried = tried?;
    removed.with_context(|| format!("{} stays in the build", trial.display()))?;
    Ok(Trial { tried })
}

/// Does [`try_old_saves`] in the folder `trial`, which it makes and leaves.
fn try_in(
    trial: &Path,
    staged: &Path,
    saves: &[PathBuf],
    limit: Duration,
    game: impl Fn(&Path) -> Command,
) -> Result<Vec<TriedSave>> {
    // Listed before the folder of the trial is among them.
    let files: Vec<_> = std::fs::read_dir(staged)?.collect::<io::Result<_>>()?;
    let copy = trial.join("game");
    std::fs::create_dir_all(&copy)?;
    for file in files {
        copy_to(&file.path(), &copy.join(file.file_name()))?;
    }
    let tries = saves.iter().map(|save| {
        let mut command = game(&copy);
        command.current_dir(&copy);
        try_one(command, save, trial, limit)
    });
    tries.collect()
}

/// Copies the file or the folder at `from` to `to`, where nothing is.
fn copy_to(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return std::fs::copy(from, to).map(drop);
    }
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        copy_to(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

/// Has the game `command` starts try the save at `path`, its outputs kept in `folder`.
fn try_one(mut command: Command, path: &Path, folder: &Path, limit: Duration) -> Result<TriedSave> {
    // Files, not pipes: a pipe no one empties would stop the game.
    let outputs = [folder.join("answer.txt"), folder.join("log.txt")];
    command
        .env(TRY_SAVE_VAR, std::path::absolute(path)?)
        // Its last lines are to say why it stopped, not where.
        .env("RUST_BACKTRACE", "0")
        .env("RUST_LIB_BACKTRACE", "0")
        .stdin(Stdio::null())
        .stdout(File::create(&outputs[0])?)
        .stderr(File::create(&outputs[1])?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`: no console opens for it.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let game = command
        .spawn()
        .context("the built game cannot be started")?;
    let ended = wait(Running(game), &outputs, limit)?;
    // One that answered is heard, however it ended after.
    if let Some(tried) = answer_in(&outputs[0])? {
        return Ok(tried);
    }
    let last = last_lines(&outputs[1])?;
    Ok(TriedSave {
        name: (path.file_name().unwrap_or_default())
            .to_string_lossy()
            .into_owned(),
        refused: Some(format!("the built game {ended} while it tried it{last}")),
        ..TriedSave::default()
    })
}

/// Waits for `game` to end, or kills it once past `limit` or what it may print; returns how it ended.
fn wait(mut game: Running, outputs: &[PathBuf], limit: Duration) -> Result<String> {
    let started = Instant::now();
    loop {
        if let Some(status) = game.0.try_wait().context("the built game is lost")? {
            return Ok(format!("stopped ({status})"));
        }
        if started.elapsed() > limit {
            return Ok(format!("went on for {} s", limit.as_secs_f32()));
        }
        for output in outputs {
            if std::fs::metadata(output)?.len() > MOST_PRINTED {
                return Ok("printed without end".to_owned());
            }
        }
        std::thread::sleep(POLL);
    }
}

/// A game running, killed if it still does when it is let go.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // One that ended has nothing to kill.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Returns what the game that printed the file at `path` says of its save.
fn answer_in(path: &Path) -> io::Result<Option<TriedSave>> {
    for line in BufReader::new(File::open(path)?).split(b'\n') {
        let line = line?;
        if let Some(tried) = TriedSave::read(String::from_utf8_lossy(&line).trim_end()) {
            return Ok(Some(tried));
        }
    }
    Ok(None)
}

/// Returns the last lines of the log at `path`, after a colon; nothing for an empty one.
fn last_lines(path: &Path) -> io::Result<String> {
    let mut log = File::open(path)?;
    let size = log.metadata()?.len();
    log.seek(SeekFrom::Start(size.saturating_sub(LOG_END)))?;
    let mut end = Vec::new();
    log.take(LOG_END).read_to_end(&mut end)?;
    let end = String::from_utf8_lossy(&end);
    let lines: Vec<&str> = end.lines().filter(|line| !line.trim().is_empty()).collect();
    let last = &lines[lines.len().saturating_sub(LAST_LINES)..];
    Ok(match last.is_empty() {
        true => String::new(),
        false => format!(": {}", last.join(" / ")),
    })
}
