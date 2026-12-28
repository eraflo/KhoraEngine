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

//! Scene files merged as Git asks for it: what is written, what is left alone, and the exit code.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::khora_core::scene::SceneFile;
use khora_sdk::khora_data::ecs::{Name, Transform, World};
use khora_sdk::khora_data::scene::{
    apply, capture_world, encoding_of, read_scene_file, write_scene_file, CompactEncoding,
    Identity, MsgPackEncoding, SceneEncoding, SceneRecord, TextEncoding,
};
use khora_sdk::trust::{ProjectTrust, TrustStore};
use khora_sdk::{SerializationGoal, SerializationService};

use crate::merge_driver::run;

/// What a file read at the trust of an undecided project may hold, in bytes.
const STRICT_CAP: usize = 16 << 20;

/// The variables a test process started as the driver finds its arguments in.
const ARGS: [&str; 4] = [
    "KHORA_TEST_MERGE_BASE",
    "KHORA_TEST_MERGE_OURS",
    "KHORA_TEST_MERGE_THEIRS",
    "KHORA_TEST_MERGE_PATH",
];

/// Runs the driver and ends the process with its code, when this one was started as the driver.
///
/// A unit test cannot start the editor: it starts itself, and calls this first.
fn act_as_the_driver() {
    let args: Option<Vec<String>> = ARGS.iter().map(|name| std::env::var(name).ok()).collect();
    if let Some(args) = args {
        std::process::exit(run(&args));
    }
}

/// The test binary, and the arguments that run the test `name` of this module alone in it.
fn this_test(name: &str) -> (PathBuf, [String; 4]) {
    let module = module_path!();
    let module = module.split_once("::").map_or(module, |(_, path)| path);
    let binary = std::env::current_exe().expect("the test binary has a path");
    let args = [
        format!("{module}::{name}"),
        "--exact".to_owned(),
        "--nocapture".to_owned(),
        "--test-threads=1".to_owned(),
    ];
    (binary, args)
}

/// A project under the temp folder, removed when dropped.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-editor-merge-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos())
        ));
        std::fs::create_dir_all(root.join("assets")).expect("the project's folder");
        let manifest = r#"{ "name": "Lantern", "engine_version": "0.9.1" }"#;
        std::fs::write(root.join("project.json"), manifest).expect("the `project.json`");
        Self(root)
    }

    /// Writes `bytes` as the file `name`, and returns its path.
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("the file is written");
        path
    }

    /// Writes the three versions as Git names them, and returns what it would run the driver with.
    ///
    /// The last names the scene in the project.
    fn hand_over(&self, [base, ours, theirs]: [&[u8]; 3]) -> [String; 4] {
        [
            self.write(".merge_file_a", base),
            self.write(".merge_file_b", ours),
            self.write(".merge_file_c", theirs),
            self.0.join("assets").join("level.kscene"),
        ]
        .map(|path| path.to_str().expect("a UTF-8 path").to_owned())
    }

    /// The names of the files beside the ones handed over, sorted.
    fn files(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).expect("the folder reads");
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("an entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A scene of a guard, 1, `x` along, and an entity 2 named `second`.
fn scene(x: f32, second: &str) -> SceneRecord {
    let mut world = World::new();
    let mut pose = Transform::identity();
    pose.translation.x = x;
    let guard = world.spawn((Name::new("guard"), pose));
    world.set_persistent_id(guard, PersistentId::authored(1));
    let other = world.spawn((Name::new(second), Transform::identity()));
    world.set_persistent_id(other, PersistentId::authored(2));
    capture_world(&world).expect("the world captures")
}

/// The scene file holding `record`, in `encoding`.
fn file(record: &SceneRecord, encoding: &dyn SceneEncoding) -> Vec<u8> {
    let file = write_scene_file(record, encoding).expect("the scene encodes");
    file.to_bytes()
}

/// The compact scene file of [`scene`].
fn compact(x: f32, second: &str) -> Vec<u8> {
    file(&scene(x, second), &CompactEncoding)
}

/// Where the guard is, and the second entity's name, in the scene file at `path` once loaded.
#[track_caller]
fn read(path: impl AsRef<Path>) -> (f32, String) {
    let bytes = std::fs::read(path).expect("the file reads");
    let file = SceneFile::from_bytes(&bytes).expect("a scene file");
    let record = read_scene_file(&file).expect("the scene reads");
    let mut world = World::new();
    apply(&mut world, &record, Identity::Keep).expect("the scene loads");
    let entity = |n| world.entity_with_id(PersistentId::authored(n));
    let guard = entity(1).expect("the guard");
    let second = entity(2).expect("the second");
    let pose = world.get::<Transform>(guard).expect("a pose");
    let name = world.get::<Name>(second).expect("a name");
    (pose.translation.x, name.as_str().to_owned())
}

#[test]
fn the_driver_merges_files_and_says_so() {
    let project = Project::new("merges");
    let base = compact(0.0, "ward");
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &TextEncoding, &MsgPackEncoding];
    for ours_in in encodings {
        // Theirs is written in another encoding: the file keeps the one it had.
        for theirs_in in encodings {
            let ours = file(&scene(4.0, "ward"), ours_in);
            let theirs = file(&scene(0.0, "prisoner"), theirs_in);
            let args = project.hand_over([&base, &ours, &theirs]);
            let files = project.files();

            assert_eq!(run(&args), 0);
            assert_eq!(read(&args[1]), (4.0, "prisoner".to_owned()));
            let written = std::fs::read(&args[1]).expect("ours reads");
            let written = SceneFile::from_bytes(&written).expect("a scene file");
            assert_eq!(encoding_of(&written), ours_in.id());
            assert_eq!(std::fs::read(&args[0]).expect("base reads"), base);
            assert_eq!(std::fs::read(&args[2]).expect("theirs reads"), theirs);
            assert_eq!(project.files(), files, "a file is left behind");
        }
    }

    // Both moved the guard: ours stands, beside what theirs alone did, and Git is told.
    let theirs = compact(9.0, "prisoner");
    let args = project.hand_over([&base, &compact(4.0, "ward"), &theirs]);
    assert_eq!(run(&args), 1);
    assert_eq!(read(&args[1]), (4.0, "prisoner".to_owned()));

    // Git may not say which file it is.
    let args = project.hand_over([&base, &compact(4.0, "ward"), &compact(0.0, "prisoner")]);
    assert_eq!(run(&args[..3]), 0);
    assert_eq!(read(&args[1]), (4.0, "prisoner".to_owned()));
}

/// The bytes of a game save of a small world.
fn a_game_save() -> Vec<u8> {
    let level = scene(0.0, "ward");
    let mut world = World::new();
    apply(&mut world, &level, Identity::Keep).expect("the scene loads");
    let file = write_scene_file(&level, &CompactEncoding).expect("the scene encodes");
    let save = SerializationService::new()
        .save_game(
            &world,
            AssetUUID::new_v5("assets/level.kscene"),
            &file,
            SerializationGoal::SmallestFileSize,
        )
        .expect("the game is saved");
    save.to_bytes()
}

/// `record` in a file past the cap of an undecided project, which reads but for that.
fn padded(record: &SceneRecord) -> Vec<u8> {
    let mut file = write_scene_file(record, &TextEncoding).expect("the scene encodes");
    file.payload.resize(file.payload.len() + STRICT_CAP, b' ');
    file.header.payload_length = file.payload.len() as u64;
    file.to_bytes()
}

#[test]
fn a_refused_file_leaves_ours_untouched() {
    let project = Project::new("refuses");
    let base = compact(0.0, "ward");
    let ours = compact(4.0, "ward");
    let theirs = compact(0.0, "prisoner");
    let garbage = b"not a scene".to_vec();
    let cut = theirs[..theirs.len() - 5].to_vec();
    let save = a_game_save();
    let heavy = padded(&scene(0.0, "prisoner"));
    for (what, refused) in [
        ("garbage", &garbage),
        ("a file cut short", &cut),
        ("a game save", &save),
        ("a file past the cap", &heavy),
    ] {
        for (which, versions) in [
            ("base", [refused, &ours, &theirs]),
            ("ours", [&base, refused, &theirs]),
            ("theirs", [&base, &ours, refused]),
        ] {
            let args = project.hand_over(versions.map(Vec::as_slice));
            let files = project.files();
            assert_eq!(run(&args), 1, "{what} as {which}");
            let left = std::fs::read(&args[1]).expect("ours reads");
            assert!(left == *versions[1], "{what} as {which}: ours is written");
            assert_eq!(project.files(), files, "{what} as {which}");
        }
    }

    // An empty file stands for no base, never for a side.
    for versions in [[&base, &Vec::new(), &theirs], [&base, &ours, &Vec::new()]] {
        let args = project.hand_over(versions.map(Vec::as_slice));
        assert_eq!(run(&args), 1);
        assert!(std::fs::read(&args[1]).expect("ours reads") == *versions[1]);
    }

    // One of the three is not there, or the arguments are not three or four.
    let args = project.hand_over([&base, &ours, &theirs]);
    for missing in [0, 2] {
        let mut args = args.clone();
        args[missing] = format!("{}-gone", args[missing]);
        assert_eq!(run(&args), 1);
    }
    let extra: Vec<String> = args.iter().cloned().chain(["more".to_owned()]).collect();
    for wrong in [&args[..0], &args[..1], &args[..2], &extra] {
        assert_eq!(run(wrong), 1, "{} arguments", wrong.len());
    }
    assert!(std::fs::read(&args[1]).expect("ours reads") == ours);
}

/// A user who trusts the project may merge what they may open: the cap is the project's.
#[test]
fn a_trusted_project_merges_a_file_past_the_strict_cap() {
    act_as_the_driver();
    let project = Project::new("trusted");
    let ours = compact(4.0, "ward");
    let args = project.hand_over([
        &compact(0.0, "ward"),
        &ours,
        &padded(&scene(0.0, "prisoner")),
    ]);
    let home = project.0.join("home");
    std::fs::create_dir_all(&home).expect("the home folder");
    let decisions = TrustStore::new(Some(home.join(".khora").join("trust.ron")));
    let started = || {
        let (binary, filter) = this_test("a_trusted_project_merges_a_file_past_the_strict_cap");
        Command::new(binary)
            .args(filter)
            .envs(ARGS.iter().zip(&args))
            .env("USERPROFILE", &home)
            .env("HOME", &home)
            .output()
            .expect("the test binary starts")
    };

    let output = started();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(std::fs::read(&args[1]).expect("ours reads") == ours);

    decisions.decide(&project.0, ProjectTrust::Trusted);
    let output = started();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(read(&args[1]), (4.0, "prisoner".to_owned()));
}

#[test]
fn an_empty_base_is_no_common_ancestor() {
    let project = Project::new("no-base");
    // The same scene on both sides, then one that differs by the guard's place.
    let ours = compact(4.0, "ward");
    let args = project.hand_over([&[], &ours, &ours]);
    assert_eq!(run(&args), 0);
    assert_eq!(read(&args[1]), (4.0, "ward".to_owned()));

    let args = project.hand_over([&[], &ours, &compact(9.0, "ward")]);
    assert_eq!(run(&args), 1);
    assert_eq!(read(&args[1]), (4.0, "ward".to_owned()));
}

/// A repository on disk whose scenes Git merges with this test binary as the driver.
struct Repository {
    project: Project,
    driver: String,
}

impl Repository {
    /// A project committed with `base` as its scene.
    fn new(name: &str, base: &[u8], test: &str) -> Self {
        let project = Project::new(name);
        project.write(".gitattributes", b"*.kscene -text -diff merge=khora\n");
        project.write("assets/level.kscene", base);
        // Outside the repository's files, and empty: the machine's settings play no part.
        std::fs::create_dir_all(project.0.join(".git")).expect("the git folder");
        project.write(".git/no-settings", b"");

        // Git runs it through a shell, which reads a backslash as an escape.
        let (binary, filter) = this_test(test);
        let binary = binary.to_str().expect("a UTF-8 path").replace('\\', "/");
        let given = ARGS.iter().zip(["%O", "%A", "%B", "%P"]);
        let given: String = given
            .map(|(name, value)| format!("{name}={value} "))
            .collect();
        let driver = format!("{given}\"{binary}\" {}", filter.join(" "));

        let repository = Self { project, driver };
        repository.done(&["init", "--quiet"]);
        repository.commit("base");
        repository.done(&["branch", "--move", "ours"]);
        repository
    }

    /// Runs `git` with `args` in the repository.
    fn git(&self, args: &[&str]) -> Output {
        let root = &self.project.0;
        Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@khora.local"])
            .args(["-c", &format!("merge.khora.driver={}", self.driver)])
            .args(args)
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", root.join(".git").join("no-settings"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            // No trust decided for the machine's user plays a part either.
            .env("USERPROFILE", root.join(".git"))
            .env("HOME", root.join(".git"))
            // Set when the tests run in a hook, where they name another repository.
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git starts")
    }

    /// Runs `git` with `args`, which must succeed, and returns what it printed.
    #[track_caller]
    fn done(&self, args: &[&str]) -> String {
        let output = self.git(args);
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn commit(&self, message: &str) {
        self.done(&["add", "."]);
        self.done(&["commit", "--quiet", "-m", message]);
    }

    fn scene(&self) -> PathBuf {
        self.project.0.join("assets").join("level.kscene")
    }

    /// Commits `theirs` on a branch and `ours` on the one the repository is on, then merges them.
    fn merge(&self, ours: &[u8], theirs: &[u8]) -> Output {
        self.done(&["checkout", "--quiet", "-b", "theirs"]);
        self.project.write("assets/level.kscene", theirs);
        self.commit("theirs");
        self.done(&["checkout", "--quiet", "ours"]);
        self.project.write("assets/level.kscene", ours);
        self.commit("ours");
        self.git(&["merge", "theirs", "-m", "merged"])
    }
}

/// From the attributes to the exit code: a real merge, run by Git itself.
#[test]
fn git_runs_the_driver() {
    act_as_the_driver();
    if Command::new("git").arg("--version").output().is_err() {
        log::warn!("no `git` here: the driver is not run by it");
        return;
    }
    let base = compact(0.0, "ward");

    let repository = Repository::new("git-merges", &base, "git_runs_the_driver");
    let output = repository.merge(&compact(4.0, "ward"), &compact(0.0, "prisoner"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(repository.scene()), (4.0, "prisoner".to_owned()));
    assert_eq!(repository.done(&["status", "--porcelain"]), "");

    let repository = Repository::new("git-conflicts", &base, "git_runs_the_driver");
    let output = repository.merge(&compact(4.0, "ward"), &compact(9.0, "prisoner"));
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(read(repository.scene()), (4.0, "prisoner".to_owned()));
    let status = repository.done(&["status", "--porcelain"]);
    assert_eq!(status, "UU assets/level.kscene\n");
    // Whoever typed the command reads what is to be settled, and where.
    let said = [output.stdout, output.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    for word in ["guard", "Transform", "translation"] {
        assert!(said.contains(word), "`{word}` is not said: {said}");
    }
}
