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

//! Whole builds of a project that keeps old saves: what lets one through, what fails it, what
//! its result says.
//!
//! The project builds a game of its own with cargo: a small program that says what the test
//! wrote for it, since the prebuilt runtime is looked for beside the editor.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Result;
use khora_sdk::saves_tried::TriedSave;

use super::TempProject;
use crate::build_game::old_saves::Trial;
use crate::build_game::{
    build_for_target, result_line, BuildOutcome, BuildPreset, BuildStrategy, BuildTarget,
};

/// The program a project builds: `SLOT` is where a build stamps its key.
///
/// It notes the save it is given in `started.txt`, at the project's root, checks it runs beside a
/// whole build, then says what `says/` has for that save, if anything, and ends.
const GAME: &str = r#"
#[used]
static SLOT: [u8; 64] = SLOT_BYTES;

fn main() {
    std::hint::black_box(&SLOT);
    let exe = std::env::current_exe().expect("its own path");
    let root = exe.ancestors().find(|at| at.join("Cargo.toml").is_file()).expect("its project");
    let save = std::env::var_os("KHORA_TRY_SAVE").expect("it is given an old save");
    let save = std::path::Path::new(&save);
    assert_eq!(std::fs::read(save).expect("the save"), b"an old save");
    let name = save.file_name().and_then(|name| name.to_str()).expect("its name");
    let started = root.join("started.txt");
    let before = std::fs::read_to_string(&started).unwrap_or_default();
    std::fs::write(&started, format!("{before}{name}\n")).expect("it is noted");
    for part in ["runtime.json", "data.pack", "index.bin", "manifest.bin"] {
        assert!(std::path::Path::new(part).is_file(), "no {part} beside it");
    }
    print!("{}", std::fs::read_to_string(root.join("says").join(name)).unwrap_or_default());
}
"#;

const MANIFEST: &str = "[package]
name = \"lantern\"
version = \"0.1.0\"
edition = \"2021\"

[workspace]
";

/// A project with a game of its own, and the previous build it has at `dist/<host>/`.
struct Project(TempProject);

impl Project {
    fn new(tag: &str) -> Result<Self> {
        let mut slot = khora_sdk::slot_magic().to_vec();
        slot.resize(64, 0);
        let main = GAME.replace("SLOT_BYTES", &format!("{slot:?}"));
        let previous = format!("dist/{}/previous.txt", BuildTarget::host().dir_name());
        let files: [(&str, &[u8]); 4] = [
            ("Cargo.toml", MANIFEST.as_bytes()),
            ("src/main.rs", main.as_bytes()),
            ("assets/notes.txt", b"an asset"),
            (&previous, b"the previous build"),
        ];
        Ok(Self(TempProject::with(tag, &files)?))
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<()> {
        let path = self.0 .0.join(rel);
        std::fs::create_dir_all(path.parent().expect("a folder"))?;
        Ok(std::fs::write(path, bytes)?)
    }

    /// Gives the project the old saves `saves` tells of, and has its game say so of each.
    fn with_saves(self, saves: &[TriedSave]) -> Result<Self> {
        for save in saves {
            self.write(&format!("saves/{}", save.name), b"an old save")?;
            let mut says = Vec::new();
            save.write_to(&mut says)?;
            self.write(&format!("says/{}", save.name), &says)?;
        }
        Ok(self)
    }

    /// Gives the project the old save `name`, which its game ends on without an answer.
    fn with_a_save_it_stops_on(self, name: &str) -> Result<Self> {
        self.write(&format!("saves/{name}"), b"an old save")?;
        Ok(self)
    }

    /// Has the project let refused saves through.
    fn allowing_refused_saves(self) -> Result<Self> {
        let json = br#"{ "name": "Lantern", "allow_refused_saves": true }"#;
        self.write("project.json", json)?;
        Ok(self)
    }

    fn build(&self) -> Result<BuildOutcome> {
        let pvfs = crate::project_vfs::ProjectVfs::open(
            self.0 .0.clone(),
            std::sync::Arc::new(khora_sdk::MetricsRegistry::new()),
        )?;
        let signer = khora_sdk::PackSigner::load_or_create(&self.0 .0.join("signing"))?;
        let (host, preset) = (BuildTarget::host(), BuildPreset::Debug);
        build_for_target(&pvfs, "Lantern", host, preset, &signer)
    }

    /// Returns the saves its game was started on since last asked, in order.
    fn started_on(&self) -> Vec<String> {
        let noted = self.0 .0.join("started.txt");
        let saves = std::fs::read_to_string(&noted).unwrap_or_default();
        let _ = std::fs::remove_file(noted);
        saves.lines().map(ToOwned::to_owned).collect()
    }

    /// Returns the names of the files of its build.
    fn built(&self) -> Result<BTreeSet<String>> {
        let dist = self.0 .0.join("dist").join(BuildTarget::host().dir_name());
        let files = std::fs::read_dir(dist)?;
        files
            .map(|file| Ok(file?.file_name().to_string_lossy().into_owned()))
            .collect()
    }

    /// Fails unless `built` is a failure that names `save`, the previous build still there, alone.
    #[track_caller]
    fn assert_refused(&self, built: &Result<BuildOutcome>, save: &str) -> Result<()> {
        let line = result_line(built);
        assert!(built.is_err(), "{line}");
        assert!(line.contains(save), "{line}");
        let previous = BTreeSet::from(["previous.txt".to_owned()]);
        assert_eq!(self.built()?, previous);
        let folders = super::folders_in(&self.0 .0.join("dist"))?;
        assert_eq!(folders, [BuildTarget::host().dir_name()]);
        Ok(())
    }
}

fn clean(name: &str) -> TriedSave {
    TriedSave {
        name: name.to_owned(),
        ..TriedSave::default()
    }
}

fn refused(name: &str) -> TriedSave {
    TriedSave {
        refused: Some("its level is gone".to_owned()),
        ..clean(name)
    }
}

/// **A project without old saves builds and starts no game**: what is in a folder of its `saves/`
/// is none, nor is a file of another kind. Given some, it starts it on each, in order.
#[test]
fn a_build_starts_its_game_only_when_there_are_old_saves() -> Result<()> {
    let project = Project::new("old-saves-none")?;
    let without = project.build()?;
    assert_eq!(without.old_saves, Trial::default(), "there is no `saves/`");
    project.write("saves/notes.txt", b"of the studio")?;
    project.write("saves/older/slot.ksave", b"an old save")?;
    let without = project.build()?;
    assert_eq!(without.old_saves, Trial::default(), "it holds none");
    assert_eq!(project.started_on(), [""; 0]);
    let saves = ["b.ksave", "a slot, été.ksave"].map(clean);

    let project = project.with_saves(&saves)?;
    let built = project.build()?;

    let [b, a] = saves;
    assert_eq!(project.started_on(), [&*a.name, &*b.name]);
    assert_eq!(built.old_saves.tried, [a, b]);
    Ok(())
}

/// **Nothing of the trial stays in the build**: it holds the files of a build that tried nothing.
#[test]
fn a_build_that_tried_old_saves_holds_what_any_build_does() -> Result<()> {
    let project = Project::new("old-saves-leave-nothing")?;
    project.build()?;
    let any = project.built()?;
    let project = project.with_saves(&[clean("slot.ksave")])?;

    project.build()?;

    assert_eq!(project.started_on(), ["slot.ksave"]);
    assert_eq!(project.built()?, any);
    Ok(())
}

/// **A save that loses something does not fail the build**, which tells what.
#[test]
fn a_save_that_loses_something_is_told_and_builds() -> Result<()> {
    let saves = [
        TriedSave {
            lost: vec!["a sword".to_owned()],
            conflicts: vec!["a chest".to_owned()],
            to_check: vec!["a door".to_owned()],
            ..clean("a.ksave")
        },
        clean("b.ksave"),
    ];
    let project = Project::new("old-saves-lose")?.with_saves(&saves)?;

    let built = project.build()?;

    assert_eq!(built.old_saves.tried, saves);
    Ok(())
}

/// **A refused save fails the build**, named with why, and the previous build stays whole.
#[test]
fn a_refused_save_fails_the_build_and_leaves_the_previous_one() -> Result<()> {
    let saves = [refused("a.ksave"), clean("b.ksave")];
    let project = Project::new("old-saves-refused")?.with_saves(&saves)?;

    let built = project.build();

    project.assert_refused(&built, "a.ksave")?;
    let line = result_line(&built);
    assert!(line.contains("its level is gone"), "{line}");
    assert_eq!(project.started_on(), ["a.ksave", "b.ksave"]);
    Ok(())
}

/// **A game that stops on a save fails the build**, that save named, and the previous one stays.
#[test]
fn a_game_that_stops_on_a_save_fails_the_build() -> Result<()> {
    let project = Project::new("old-saves-stop")?
        .with_a_save_it_stops_on("slot.ksave")?
        .with_saves(&[clean("z.ksave")])?;

    let built = project.build();

    project.assert_refused(&built, "slot.ksave")
}

/// **A project that allows refused saves is built with one**, and the result names it.
#[test]
fn a_project_that_allows_refused_saves_is_built_and_says_so() -> Result<()> {
    let project = Project::new("old-saves-allowed")?
        .with_saves(&[refused("slot.ksave")])?
        .allowing_refused_saves()?;

    let built = project.build()?;

    assert_eq!(built.old_saves.tried, [refused("slot.ksave")]);
    assert!(!project.built()?.contains("previous.txt"));
    let line = result_line(&Ok(built));
    assert!(line.contains("refused"), "{line}");
    Ok(())
}

/// **A project that allows refused saves is built though its game stops on one**, and says so.
#[test]
fn a_project_that_allows_refused_saves_is_built_though_its_game_stops() -> Result<()> {
    let project = Project::new("old-saves-stop-allowed")?
        .with_a_save_it_stops_on("slot.ksave")?
        .allowing_refused_saves()?;

    let built = project.build()?;

    let [stopped] = &built.old_saves.tried[..] else {
        panic!("one save was there: {:?}", built.old_saves);
    };
    assert!(stopped.refused.is_some(), "{stopped:?}");
    let line = result_line(&Ok(built));
    assert!(line.contains("slot.ksave"), "{line}");
    Ok(())
}

/// **The line a build is reported by counts the old saves tried**, and speaks of none when none was.
#[test]
fn the_result_line_counts_the_old_saves_tried() {
    let outcome = |old_saves| {
        let outcome = BuildOutcome {
            strategy: BuildStrategy::CargoBuild,
            output_dir: PathBuf::from("dist"),
            binary_path: PathBuf::from("dist/game"),
            asset_count: 0,
            pack_bytes: 0,
            left_out: Vec::new(),
            reclaimed: Vec::new(),
            old_saves,
        };
        result_line(&Ok(outcome))
    };
    let tried = ["a.ksave", "b.ksave", "c.ksave"].map(clean).to_vec();

    let none = outcome(Trial::default());
    let three = outcome(Trial { tried });

    assert!(!none.contains("save"), "{none}");
    assert!(three.contains("save") && three.contains('3'), "{three}");
}
