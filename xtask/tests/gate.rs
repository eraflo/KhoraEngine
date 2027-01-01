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

//! The parts of `cargo xtask gate` that read files: the state of a real git
//! tree, the receipts on disk, and whole runs of the gate on a scripted host.
//! No test runs cargo.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use xtask::gate::*;

/// The files each scratch tree starts with.
const TREE_FILES: [(&str, &str); 6] = [
    (".gitignore", "target/\ndebug/\nnode_modules/\n*.log\n"),
    (".cargo/config.toml", "[alias]\nt = \"test\"\n"),
    ("Cargo.toml", "[profile.dev]\nopt-level = 0\n"),
    ("Cargo.lock", "version = 4\n"),
    ("crates/a/src/lib.rs", "pub fn a() {}\n"),
    ("crates/b/src/lib.rs", "pub fn b() {}\n"),
];

/// Returns an absent folder of the test `name`'s own, what a former run left in it deleted.
fn scratch(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("gate")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("delete what a former run left");
    }
    folder
}

/// Writes `text` at `path`, making its folders.
fn write_file(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file has a folder")).expect("make the folder");
    fs::write(path, text).expect("write the file");
}

/// Runs git in `folder`, which must hold a repository of its own or be given one by `args`.
fn git(folder: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            command.env_remove(&name);
        }
    }
    // The scratch folders stand inside the engine's own repository: git must
    // never climb to it, whatever became of the scratch one.
    command.env(
        "GIT_CEILING_DIRECTORIES",
        folder.parent().expect("a scratch tree has a parent"),
    );
    let output = command
        .current_dir(folder)
        .args(["-c", "user.name=Gate Test", "-c", "user.email=gate@test"])
        .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
        .args(["-c", "core.hooksPath=no-hooks"])
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn var(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

fn step(id: &'static str, args: &[&str]) -> Step {
    Step {
        id,
        name: id,
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
        envs: Vec::new(),
        reads: Reads::Everything,
        reruns_failed_tests: false,
    }
}

/// A small git tree of its own, every file staged and none committed.
struct Tree {
    root: PathBuf,
}

impl Tree {
    /// Makes the tree at the root of the test `name`'s folder.
    fn new(name: &str) -> Self {
        Self::at(scratch(name))
    }

    fn at(root: PathBuf) -> Self {
        fs::create_dir_all(&root).expect("make the tree's root");
        git(&root, &["init", "--quiet", "--template="]);
        let tree = Self { root };
        for (file, text) in TREE_FILES {
            tree.write(file, text);
        }
        git(&tree.root, &["add", "--all"]);
        tree
    }

    fn write(&self, file: &str, text: &str) {
        write_file(&self.root.join(file), text);
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.root.join(file)).expect("delete a file");
    }

    fn inputs(&self) -> Inputs {
        Inputs {
            root: self.root.clone(),
            cargo_home: None,
            env: Vec::new(),
            tools: vec!["rustc 1.95.0".to_owned(), "cargo 1.95.0".to_owned()],
        }
    }

    fn state(&self) -> TreeState {
        read(&self.inputs())
    }
}

fn read(inputs: &Inputs) -> TreeState {
    TreeState::read(inputs).expect("read the tree's state")
}

/// Checks that a step passed on `before` has to run again on `after`.
fn assert_differs(before: &TreeState, after: &TreeState, what: &str) {
    let step = step("tests", &["test"]);
    assert!(before != after, "{what}: the state did not change");
    assert_ne!(
        before.fingerprint(&step),
        after.fingerprint(&step),
        "{what}: a stale receipt would skip the step"
    );
}

/// Checks that a step passed on `before` is not run again on `after`.
fn assert_same(before: &TreeState, after: &TreeState, what: &str) {
    let step = step("tests", &["test"]);
    assert!(before == after, "{what}: the state changed");
    assert_eq!(
        before.fingerprint(&step),
        after.fingerprint(&step),
        "{what}"
    );
}

mod gate_tree_state {
    use super::*;

    /// Names the file the child process of a test writes its answer to.
    const ANSWER: &str = "XTASK_GATE_TEST_ANSWER";
    /// Names the tree the child process of a test reads.
    const ROOT: &str = "XTASK_GATE_TEST_ROOT";

    /// Checks that `edit` changes the state of a fresh tree.
    fn assert_edit_differs(name: &str, edit: impl FnOnce(&Tree)) {
        let tree = Tree::new(name);
        let before = tree.state();
        edit(&tree);
        assert_differs(&before, &tree.state(), name);
    }

    /// Checks that `edit` leaves the state of a fresh tree as it is.
    fn assert_edit_is_same(name: &str, edit: impl FnOnce(&Tree)) {
        let tree = Tree::new(name);
        let before = tree.state();
        edit(&tree);
        assert_same(&before, &tree.state(), name);
    }

    #[test]
    fn a_tree_read_twice_is_the_same() {
        assert_edit_is_same("read-twice", |_| {});
    }

    #[test]
    fn a_file_written_again_with_its_own_text_changes_nothing() {
        assert_edit_is_same("same-text", |tree| {
            tree.write("crates/a/src/lib.rs", "pub fn a() {}\n");
        });
    }

    #[test]
    fn an_added_file_changes_the_state() {
        assert_edit_differs("added", |tree| tree.write("crates/a/src/new.rs", ""));
    }

    #[test]
    fn a_deleted_file_changes_the_state() {
        assert_edit_differs("deleted", |tree| {
            tree.remove("crates/a/src/lib.rs");
            git(&tree.root, &["add", "--all"]);
        });
    }

    #[test]
    fn a_tracked_file_deleted_without_telling_git_changes_the_state() {
        assert_edit_differs("deleted-unstaged", |tree| {
            tree.remove("crates/a/src/lib.rs");
        });
    }

    #[test]
    fn a_renamed_file_changes_the_state() {
        assert_edit_differs("renamed", |tree| {
            let src = tree.root.join("crates/a/src");
            fs::rename(src.join("lib.rs"), src.join("bil.rs")).expect("rename a file");
        });
    }

    #[test]
    fn an_edit_of_the_same_length_and_date_changes_the_state() {
        assert_edit_differs("same-length", |tree| {
            let path = tree.root.join("crates/a/src/lib.rs");
            let date = fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .expect("read the file's date");
            tree.write("crates/a/src/lib.rs", "pub fn z() {}\n");
            fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(date))
                .expect("put the file's date back");
        });
    }

    #[test]
    fn an_emptied_file_changes_the_state_and_is_not_a_deleted_one() {
        let tree = Tree::new("emptied");
        let full = tree.state();
        tree.write("crates/a/src/lib.rs", "");
        let empty = tree.state();
        tree.remove("crates/a/src/lib.rs");

        assert_differs(&full, &empty, "a file emptied");
        assert_differs(&empty, &tree.state(), "an empty file deleted");
    }

    #[test]
    fn an_untracked_file_counts_when_added_and_again_when_git_tracks_it() {
        // Checks of `xtask/tests/layout.rs` read which files git tracks.
        let tree = Tree::new("untracked-staged");
        let before = tree.state();
        tree.write("crates/a/src/new.rs", "pub fn new() {}\n");
        let untracked = tree.state();
        git(&tree.root, &["add", "--all"]);
        let staged = tree.state();

        assert_differs(&before, &untracked, "an untracked file added");
        assert_differs(&untracked, &staged, "the file staged");
        assert_differs(&before, &staged, "a file added and staged");
    }

    #[test]
    fn a_file_git_tracks_no_more_changes_the_state_though_it_stays_on_disk() {
        assert_edit_differs("untracked-again", |tree| {
            git(
                &tree.root,
                &["rm", "--quiet", "--cached", "crates/a/src/lib.rs"],
            );
            assert!(tree.root.join("crates/a/src/lib.rs").is_file());
        });
    }

    #[test]
    fn committing_what_is_staged_changes_nothing() {
        let tree = Tree::new("committed");
        git(&tree.root, &["commit", "--quiet", "--message", "base"]);
        tree.write("crates/a/src/new.rs", "pub fn new() {}\n");
        tree.write("crates/a/src/lib.rs", "pub fn edited() {}\n");
        git(&tree.root, &["add", "--all"]);
        let staged = tree.state();
        git(&tree.root, &["commit", "--quiet", "--message", "new"]);

        assert_same(&staged, &tree.state(), "a new file and an edit committed");
    }

    #[test]
    fn staging_an_edit_of_a_tracked_file_changes_nothing() {
        let tree = Tree::new("edit-staged");
        git(&tree.root, &["commit", "--quiet", "--message", "base"]);
        tree.write("crates/a/src/lib.rs", "pub fn edited() {}\n");
        let edited = tree.state();
        git(&tree.root, &["add", "--all"]);

        assert_same(&edited, &tree.state(), "the edit staged");
    }

    #[test]
    fn an_ignored_file_at_the_root_changes_nothing() {
        assert_edit_is_same("ignored-root", |tree| tree.write("notes.log", "a note"));
    }

    #[test]
    fn an_ignored_module_cargo_would_compile_counts() {
        let tree = Tree::new("ignored-module");
        let mut before = tree.state();

        for folder in ["crates/a", "xtask", "examples/game", "workspace-hack"] {
            let module = format!("{folder}/src/debug/mod.rs");
            tree.write(&module, "pub fn one() {}");
            let after = tree.state();
            assert_differs(&before, &after, &format!("{module} added"));
            before = after;
        }
        tree.write("crates/a/src/debug/mod.rs", "pub fn two() {}");
        assert_differs(&before, &tree.state(), "an ignored module edited");
    }

    #[test]
    fn an_ignored_module_staged_by_force_changes_the_state() {
        // `no_tracked_ignored_files` of `xtask` fails from then on.
        let tree = Tree::new("ignored-module-staged");
        tree.write("crates/a/src/debug/mod.rs", "pub fn one() {}");
        let before = tree.state();
        git(&tree.root, &["add", "--force", "crates/a/src/debug/mod.rs"]);

        assert_differs(&before, &tree.state(), "an ignored module tracked");
    }

    #[test]
    fn an_ignored_page_of_the_book_or_of_the_agent_docs_counts() {
        // The link checks of `xtask` read these folders from the disk.
        let tree = Tree::new("ignored-page");

        for page in ["docs/src/debug/page.md", ".agent/engine/debug/page.md"] {
            tree.write(page, "[one](./one.md)");
            let before = tree.state();
            tree.write(page, "[two](./two.md)");
            assert_differs(&before, &tree.state(), &format!("{page} edited"));
        }
    }

    #[test]
    fn what_a_build_leaves_in_a_target_or_node_modules_folder_changes_nothing() {
        assert_edit_is_same("build-output", |tree| {
            tree.write("crates/a/target/debug/a.d", "output");
            tree.write("crates/a/tests/case/target/out.rs", "output");
            tree.write("examples/game/node_modules/p/index.js", "module");
        });
    }

    #[test]
    fn a_tracked_module_named_target_counts() {
        let tree = Tree::new("tracked-target");
        tree.write("crates/a/src/target/mod.rs", "pub fn one() {}");
        git(
            &tree.root,
            &["add", "--force", "crates/a/src/target/mod.rs"],
        );
        let before = tree.state();
        tree.write("crates/a/src/target/mod.rs", "pub fn two() {}");

        assert_differs(&before, &tree.state(), "a tracked `target` module edited");
    }

    #[test]
    fn an_untracked_nested_checkout_counts() {
        assert_edit_differs("nested-checkout", |tree| {
            let nested = tree.root.join("nested");
            write_file(&nested.join("file.txt"), "text");
            git(&nested, &["init", "--quiet", "--template="]);
            git(&nested, &["add", "--all"]);
            git(&nested, &["commit", "--quiet", "--message", "nested"]);
        });
    }

    #[test]
    fn text_moved_from_a_file_to_the_next_changes_the_state() {
        let tree = Tree::new("moved-between-files");
        tree.write("one.txt", "ab");
        tree.write("two.txt", "c");
        let before = tree.state();
        tree.write("one.txt", "a");
        tree.write("two.txt", "bc");

        assert_differs(&before, &tree.state(), "a letter moved to the next file");
    }

    #[test]
    fn text_moved_from_a_name_to_its_content_changes_the_state() {
        let tree = Tree::new("moved-from-name");
        tree.write("wordy", "z");
        let before = tree.state();
        tree.remove("wordy");
        tree.write("word", "yz");

        assert_differs(&before, &tree.state(), "a letter moved out of the name");
    }

    #[test]
    fn a_file_named_with_a_space_and_an_accent_is_read() {
        let tree = Tree::new("odd-name");
        tree.write("crates/a/src/\u{e9}t\u{e9} deux.rs", "one");
        git(&tree.root, &["add", "--all"]);
        let before = tree.state();
        tree.write("crates/a/src/\u{e9}t\u{e9} deux.rs", "two");

        assert_differs(&before, &tree.state(), "the file edited");
    }

    #[test]
    fn the_lock_the_profile_and_the_cargo_configuration_of_the_tree_count() {
        let tree = Tree::new("cargo-files");
        let mut before = tree.state();

        for (file, text) in [
            ("Cargo.lock", "version = 5\n"),
            ("Cargo.toml", "[profile.dev]\nopt-level = 1\n"),
            (".cargo/config.toml", "[alias]\nt = \"nextest\"\n"),
        ] {
            tree.write(file, text);
            let after = tree.state();
            assert_differs(&before, &after, file);
            before = after;
        }
    }

    #[test]
    fn the_configuration_of_each_folder_above_the_tree_counts() {
        let base = scratch("above");
        let tree = Tree::at(base.join("outer/root"));
        let original = tree.state();
        let files = [
            "outer/.cargo/config.toml",
            ".cargo/config",
            "outer/rustfmt.toml",
            ".rustfmt.toml",
        ];

        let mut before = original.clone();
        for file in files {
            for text in ["# one", "# two"] {
                write_file(&base.join(file), text);
                let after = tree.state();
                assert_differs(&before, &after, &format!("{file} holds `{text}`"));
                before = after;
            }
        }
        for file in files {
            fs::remove_file(base.join(file)).expect("delete a configuration");
        }
        let removed = tree.state();
        assert_differs(&before, &removed, "the configurations deleted");
        assert_same(&original, &removed, "the tree as it was first");
    }

    #[test]
    fn the_configuration_in_cargo_home_counts_and_nothing_else_there() {
        let base = scratch("cargo-home");
        let tree = Tree::at(base.join("root"));
        let home = base.join("home");
        fs::create_dir_all(&home).expect("make the cargo home");
        let mut inputs = tree.inputs();
        inputs.cargo_home = Some(home.clone());
        let original = read(&inputs);

        write_file(&home.join("registry/index.txt"), "a crate");
        assert_same(&original, &read(&inputs), "a crate downloaded");

        let mut before = original.clone();
        for file in ["config.toml", "config"] {
            for text in ["# one", "# two"] {
                write_file(&home.join(file), text);
                let after = read(&inputs);
                assert_differs(&before, &after, &format!("{file} holds `{text}`"));
                before = after;
            }
            fs::remove_file(home.join(file)).expect("delete a configuration");
            let removed = read(&inputs);
            assert_differs(&before, &removed, &format!("{file} deleted"));
            assert_same(&original, &removed, "the home as it was first");
            before = removed;
        }
    }

    #[test]
    fn a_variable_of_the_build_counts_when_set_and_when_changed() {
        let tree = Tree::new("env-build");
        let mut inputs = tree.inputs();
        let unset = read(&inputs);

        for name in [
            "RUSTFLAGS",
            "CARGO_PROFILE_DEV_DEBUG",
            "KHORA_X",
            "rustflags",
        ] {
            inputs.env = vec![var(name, "1")];
            let one = read(&inputs);
            inputs.env = vec![var(name, "2")];
            let two = read(&inputs);

            assert_differs(&unset, &one, &format!("{name} set"));
            assert_differs(&unset, &two, &format!("{name} set to another value"));
            assert_differs(&one, &two, &format!("{name} changed"));
        }
    }

    #[test]
    fn a_variable_set_to_nothing_is_not_an_absent_one() {
        // An empty `RUSTFLAGS` overrides the flags of the cargo configuration.
        let tree = Tree::new("env-empty");
        let mut inputs = tree.inputs();
        let unset = read(&inputs);
        inputs.env = vec![var("RUSTFLAGS", "")];

        assert_differs(&unset, &read(&inputs), "RUSTFLAGS set to nothing");
    }

    #[test]
    fn each_variable_a_compiler_or_a_test_reads_counts() {
        let tree = Tree::new("env-names");
        let mut inputs = tree.inputs();
        let unset = read(&inputs);

        for name in [
            "RUSTUP_TOOLCHAIN",
            "NEXTEST_PROFILE",
            "WGPU_BACKEND",
            "VK_ICD_FILENAMES",
            "CC",
            "CXX",
            "AR",
            "CFLAGS",
            "CXXFLAGS",
            "LDFLAGS",
            "LIB",
            "Include",
        ] {
            inputs.env = vec![var(name, "1")];
            assert_differs(&unset, &read(&inputs), name);
        }
    }

    #[test]
    fn a_variable_of_the_terminal_changes_nothing() {
        let tree = Tree::new("env-terminal");
        let mut inputs = tree.inputs();
        let unset = read(&inputs);

        inputs.env = ["TERM", "CLAUDE_X", "PATH", "LIBRARY", "CCACHE_DIR", "MY_CC"]
            .map(|name| var(name, "1"))
            .to_vec();

        assert_same(&unset, &read(&inputs), "variables no step reads");
    }

    #[test]
    fn the_order_of_the_variables_changes_nothing() {
        let tree = Tree::new("env-order");
        let mut inputs = tree.inputs();
        inputs.env = vec![var("RUSTFLAGS", "1"), var("TERM", "2"), var("KHORA_X", "3")];
        let before = read(&inputs);
        inputs.env.reverse();

        assert_same(&before, &read(&inputs), "the variables in another order");
    }

    #[test]
    fn text_moved_from_a_variable_name_to_its_value_changes_the_state() {
        let tree = Tree::new("env-boundary");
        let mut inputs = tree.inputs();
        inputs.env = vec![var("KHORA_AB", "C")];
        let before = read(&inputs);
        inputs.env = vec![var("KHORA_A", "BC")];

        assert_differs(&before, &read(&inputs), "a letter moved out of the name");
    }

    #[test]
    fn the_version_of_a_tool_counts() {
        let tree = Tree::new("tools");
        let mut inputs = tree.inputs();
        inputs.tools = vec!["rustc 1.95.0".to_owned(), "nextest 0.9.114".to_owned()];
        let before = read(&inputs);
        inputs.tools[1] = "nextest 0.9.115".to_owned();

        assert_differs(&before, &read(&inputs), "nextest updated");
    }

    #[test]
    fn a_folder_of_no_git_tree_is_an_error() {
        // Outside the repository: from a scratch folder, git would climb to it.
        let folder =
            std::env::temp_dir().join(format!("khora-gate-no-tree-{}", std::process::id()));
        write_file(&folder.join("Cargo.toml"), "");
        let inputs = Inputs {
            root: folder.clone(),
            cargo_home: None,
            env: Vec::new(),
            tools: Vec::new(),
        };

        let state = TreeState::read(&inputs);

        let _ = fs::remove_dir_all(&folder);
        assert!(state.is_err(), "a folder git knows nothing of was read");
    }

    #[test]
    fn a_tree_whose_repository_is_gone_is_an_error() {
        let root = scratch("repository-gone");
        write_file(&root.join("Cargo.toml"), "");
        write_file(&root.join(".git"), "gitdir: nowhere\n");
        let inputs = Inputs {
            root,
            cargo_home: None,
            env: Vec::new(),
            tools: Vec::new(),
        };

        assert!(TreeState::read(&inputs).is_err());
    }

    /// Runs itself in a child process, whose environment alone holds a hook's variables.
    #[test]
    fn the_variables_of_a_git_hook_do_not_redirect_the_reading() {
        let fingerprint_of =
            |root: PathBuf| Tree { root }.state().fingerprint(&step("tests", &["test"]));
        if let (Some(root), Some(answer)) = (std::env::var_os(ROOT), std::env::var_os(ANSWER)) {
            fs::write(answer, fingerprint_of(root.into())).expect("write the answer");
            return;
        }

        let base = scratch("git-hook");
        let tree = Tree::at(base.join("root"));
        let other = Tree::at(base.join("other"));
        other.write("only-here.rs", "");
        git(&other.root, &["add", "--all"]);
        let answer = base.join("answer.txt");
        let expected = fingerprint_of(tree.root.clone());

        let child = Command::new(std::env::current_exe().expect("this test's program"))
            .args([
                "gate_tree_state::the_variables_of_a_git_hook_do_not_redirect_the_reading",
                "--exact",
            ])
            .env(ROOT, &tree.root)
            .env(ANSWER, &answer)
            .env("GIT_DIR", other.root.join(".git"))
            .env("GIT_INDEX_FILE", other.root.join(".git/index"))
            .env("GIT_WORK_TREE", &other.root)
            .output()
            .expect("run the child process");

        assert!(child.status.success(), "{child:?}");
        let read_by_child = fs::read_to_string(&answer).expect("the child's answer");
        assert_eq!(read_by_child, expected);
    }
}

mod gate_fingerprint {
    use super::*;

    /// Checks that no two of `steps` share a fingerprint on one state.
    fn assert_all_differ(name: &str, steps: &[Step]) {
        let state = Tree::new(name).state();
        for (at, one) in steps.iter().enumerate() {
            assert_eq!(state.fingerprint(one), state.fingerprint(&one.clone()));
            for other in &steps[at + 1..] {
                assert_ne!(
                    state.fingerprint(one),
                    state.fingerprint(other),
                    "{one:?} and {other:?} would share a receipt"
                );
            }
        }
    }

    #[test]
    fn two_steps_of_one_command_have_two_fingerprints() {
        assert_all_differ(
            "two-steps",
            &[
                step("tests", &["test"]),
                step("docs", &["test"]),
                step("teststest", &[]),
            ],
        );
    }

    #[test]
    fn the_arguments_and_where_each_ends_count() {
        assert_all_differ(
            "step-args",
            &[
                step("tests", &["a", "b"]),
                step("tests", &["a", "c"]),
                step("tests", &["a b"]),
                step("tests", &["ab"]),
                step("tests", &["b", "a"]),
                step("tests", &["a", "b", ""]),
            ],
        );
    }

    #[test]
    fn the_variables_a_step_sets_count() {
        let with = |envs: &[(&str, &str)]| Step {
            envs: envs.iter().map(|(name, value)| var(name, value)).collect(),
            ..step("docs", &["doc"])
        };

        assert_all_differ(
            "step-envs",
            &[
                with(&[]),
                with(&[("RUSTDOCFLAGS", "-D warnings")]),
                with(&[("RUSTDOCFLAGS", "")]),
                with(&[("RUSTDOCFLAG", "S-D warnings")]),
                step("docs", &["doc", "RUSTDOCFLAGS", "-D warnings"]),
            ],
        );
    }
}

mod gate_receipts {
    use super::*;

    fn receipt(fingerprint: &str) -> Receipt {
        Receipt {
            fingerprint: fingerprint.to_owned(),
            seconds: 12.25,
            unstable: Vec::new(),
        }
    }

    fn unstable(name: &str, failure: &str) -> UnstableTest {
        UnstableTest {
            id: TestId {
                binary: "khora-core::it".to_owned(),
                name: name.to_owned(),
            },
            passed_alone: 3,
            runs_alone: 3,
            failure: failure.to_owned(),
        }
    }

    #[test]
    fn a_receipt_is_read_back_as_it_was_written() {
        let folder = scratch("receipt-round-trip").join("target/gate");
        let receipts = Receipts::new(folder.clone());
        let plain = receipt("abc");
        let mut full = receipt("def");
        full.unstable = vec![
            unstable(
                "a::b",
                "left: \"a\\b\"\r\n\tright: 'c'\n\"\"\" ''' \u{1b}[31m\u{e9}\n",
            ),
            unstable("a::c", ""),
        ];

        receipts.write("docs", &plain).expect("write a receipt");
        receipts.write("tests", &full).expect("write a receipt");

        assert_eq!(receipts.read("docs"), Some(plain));
        assert_eq!(receipts.read("tests"), Some(full));
        assert!(folder.join("tests.toml").is_file(), "one file per step");
    }

    #[test]
    fn a_receipt_replaces_the_one_before_it() {
        let receipts = Receipts::new(scratch("receipt-replaced"));
        let mut long = receipt("a long fingerprint");
        long.unstable = vec![unstable("a::b", "a long text")];
        receipts.write("docs", &long).expect("write a receipt");
        receipts
            .write("docs", &receipt("b"))
            .expect("write a receipt");

        assert_eq!(receipts.read("docs"), Some(receipt("b")));
    }

    #[test]
    fn an_absent_receipt_is_none() {
        let receipts = Receipts::new(scratch("receipt-absent"));
        assert_eq!(receipts.read("docs"), None, "no folder");

        receipts
            .write("tests", &receipt("a"))
            .expect("write a receipt");
        assert_eq!(receipts.read("docs"), None, "another step's receipt");
    }

    #[test]
    fn a_receipt_that_cannot_be_understood_is_none() {
        let folder = scratch("receipt-malformed");
        let receipts = Receipts::new(folder.clone());
        let file = folder.join("docs.toml");
        receipts
            .write("docs", &receipt("0123456789"))
            .expect("write a receipt");
        let text = fs::read_to_string(&file).expect("read the receipt's file");
        let cut = text.find("56789").expect("the file holds the fingerprint");

        for (what, bytes) in [
            ("cut in its fingerprint", &text.as_bytes()[..cut]),
            ("empty", b"".as_slice()),
            ("not TOML", b"{ no receipt".as_slice()),
            ("another TOML document", b"a = 1\n".as_slice()),
            ("not text", b"\xff\xfe\x00".as_slice()),
        ] {
            fs::write(&file, bytes).expect("damage the receipt");
            assert_eq!(receipts.read("docs"), None, "{what}");
        }

        fs::remove_file(&file).expect("delete the receipt");
        fs::create_dir(&file).expect("make a folder in its place");
        assert_eq!(receipts.read("docs"), None, "a folder");
    }

    #[test]
    fn a_receipt_forgotten_twice_is_gone_and_leaves_the_others() {
        let receipts = Receipts::new(scratch("receipt-forgotten"));
        receipts.forget("docs").expect("forget without a folder");
        for id in ["docs", "tests"] {
            receipts.write(id, &receipt("a")).expect("write a receipt");
        }

        receipts.forget("docs").expect("forget a receipt");
        receipts.forget("docs").expect("forget it again");

        assert_eq!(receipts.read("docs"), None);
        assert_eq!(receipts.read("tests"), Some(receipt("a")));
    }

    #[test]
    fn a_receipt_that_cannot_be_written_is_an_error() {
        let base = scratch("receipt-unwritable");
        write_file(&base.join("file"), "");
        let receipts = Receipts::new(base.join("file/gate"));

        assert!(receipts.write("docs", &receipt("a")).is_err());
        assert_eq!(receipts.read("docs"), None);
    }
}

mod gate_run {
    use super::*;

    /// The binary and the name of the test the scripted reports speak of.
    const FLAKY: (&str, &str) = ("flaky", "tests::fails");

    /// What one command of the scripted host does.
    struct Run {
        exit: Result<i32, &'static str>,
        report: Option<String>,
        /// The state the tree is in once the command ended, when it changes it.
        leaves: Option<Option<TreeState>>,
    }

    impl Run {
        fn exits(code: i32) -> Self {
            Self {
                exit: Ok(code),
                report: None,
                leaves: None,
            }
        }

        fn cannot_start() -> Self {
            Self {
                exit: Err("program not found"),
                ..Self::exits(0)
            }
        }

        fn reporting(mut self, report: impl Into<String>) -> Self {
            self.report = Some(report.into());
            self
        }

        /// Makes the tree change while the command runs, to `None` when it can be read no more.
        fn leaving(mut self, state: Option<&TreeState>) -> Self {
            self.leaves = Some(state.cloned());
            self
        }
    }

    /// A machine whose commands do what the test scripted, a success by default.
    struct ScriptedHost {
        state: Option<TreeState>,
        script: BTreeMap<&'static str, VecDeque<Run>>,
        report: Option<String>,
        ran: Vec<Step>,
        receipts: Receipts,
        /// The steps that ran while a receipt still said they passed.
        ran_with_receipt: Vec<&'static str>,
    }

    impl ScriptedHost {
        fn script(mut self, id: &'static str, runs: impl IntoIterator<Item = Run>) -> Self {
            self.script.insert(id, runs.into_iter().collect());
            self
        }

        fn ran(&self) -> Vec<&'static str> {
            self.ran.iter().map(|step| step.id).collect()
        }
    }

    impl Host for ScriptedHost {
        fn state(&mut self) -> anyhow::Result<TreeState> {
            let state = self.state.clone();
            state.ok_or_else(|| anyhow::anyhow!("git cannot answer"))
        }

        fn run(&mut self, step: &Step) -> anyhow::Result<i32> {
            self.ran.push(step.clone());
            if self.receipts.read(step.id).is_some() {
                self.ran_with_receipt.push(step.id);
            }
            let scripted = self.script.get_mut(step.id).and_then(VecDeque::pop_front);
            let run = scripted.unwrap_or_else(|| Run::exits(0));
            self.report = run.report;
            if let Some(state) = run.leaves {
                self.state = state;
            }
            run.exit.map_err(anyhow::Error::msg)
        }

        fn take_test_report(&mut self) -> Option<String> {
            self.report.take()
        }
    }

    /// One test's receipts, and the states its tree goes through.
    struct Bench {
        receipts: Receipts,
        a: TreeState,
        b: TreeState,
    }

    impl Bench {
        fn new(name: &str) -> Self {
            let base = scratch(name);
            Self::with_receipts(&base, base.join("receipts"))
        }

        fn with_receipts(base: &Path, folder: PathBuf) -> Self {
            let tree = Tree::at(base.join("tree"));
            let a = tree.state();
            tree.write("crates/a/src/lib.rs", "pub fn b() {}\n");
            Self {
                receipts: Receipts::new(folder),
                a,
                b: tree.state(),
            }
        }

        /// Returns a host whose tree is in `state`, or cannot be read.
        fn host(&self, state: Option<&TreeState>) -> ScriptedHost {
            ScriptedHost {
                state: state.cloned(),
                script: BTreeMap::new(),
                report: None,
                ran: Vec::new(),
                receipts: self.receipts.clone(),
                ran_with_receipt: Vec::new(),
            }
        }

        fn run(&self, host: &mut ScriptedHost) -> GateReport {
            run_gate(host, &steps(), &self.receipts, false)
        }

        /// Runs a gate where every command succeeds, and returns the steps that ran.
        fn ran_on(&self, state: &TreeState) -> Vec<&'static str> {
            let mut host = self.host(Some(state));
            assert!(self.run(&mut host).passed());
            host.ran()
        }

        /// Returns the steps that have a receipt.
        fn receipted(&self) -> Vec<&'static str> {
            ALL.into_iter()
                .filter(|id| self.receipts.read(id).is_some())
                .collect()
        }
    }

    /// The ids of [`steps`], in order.
    const ALL: [&str; 4] = ["format", "clippy", "tests", "docs"];

    /// Returns a small gate, whose third step runs its failed tests again.
    fn steps() -> Vec<Step> {
        let mut steps: Vec<Step> = ALL.into_iter().map(|id| step(id, &["do", id])).collect();
        steps[2].reruns_failed_tests = true;
        steps
    }

    fn statuses(report: &GateReport) -> Vec<&'static str> {
        report
            .steps
            .iter()
            .map(|step| match step.outcome {
                Outcome::Passed => "passed",
                Outcome::AlreadyPassed => "already",
                Outcome::Failed(_) => "failed",
                Outcome::NotRun => "not run",
            })
            .collect()
    }

    /// Returns the reason of the step `id`, which failed.
    fn reason(report: &GateReport, id: &str) -> String {
        let step = report.steps.iter().find(|step| step.id == id);
        match step.map(|step| &step.outcome) {
            Some(Outcome::Failed(reason)) => reason.clone(),
            other => panic!("{id} did not fail: {other:?}"),
        }
    }

    /// Writes one suite of a report, a failing test given with its text.
    fn suite(binary: &str, tests: &[(&str, Option<&str>)]) -> String {
        let cases: String = tests
            .iter()
            .map(|(name, failure)| {
                let failure = failure
                    .map(|text| format!("<failure type=\"t\">{text}</failure>"))
                    .unwrap_or_default();
                format!("<testcase name=\"{name}\" classname=\"{binary}\">{failure}</testcase>")
            })
            .collect();
        format!("<testsuite name=\"{binary}\">{cases}</testsuite>")
    }

    fn document(suites: &str) -> String {
        format!("<testsuites name=\"nextest-run\">{suites}</testsuites>")
    }

    /// Returns the report of a run where [`FLAKY`] failed and another test passed.
    fn failed_under_load() -> String {
        document(&suite(
            FLAKY.0,
            &[("tests::passes", None), (FLAKY.1, Some("under load"))],
        ))
    }

    /// Returns the report of [`FLAKY`] run alone, passing or not, once per entry of `passes`.
    fn alone(passes: &[bool]) -> String {
        let suites: String = passes
            .iter()
            .enumerate()
            .map(|(run, &passed)| {
                let failure = (!passed).then_some("alone");
                suite(&format!("{}@stress-{run}", FLAKY.0), &[(FLAKY.1, failure)])
            })
            .collect();
        document(&suites)
    }

    /// Returns what the gate says of [`FLAKY`] once it passed alone.
    fn flaky() -> UnstableTest {
        UnstableTest {
            id: TestId {
                binary: FLAKY.0.to_owned(),
                name: FLAKY.1.to_owned(),
            },
            passed_alone: 3,
            runs_alone: 3,
            failure: "under load".to_owned(),
        }
    }

    #[test]
    fn a_second_run_on_the_same_tree_runs_nothing() {
        let bench = Bench::new("run-twice");
        let mut first = bench.host(Some(&bench.a));
        let report = bench.run(&mut first);
        assert_eq!(first.ran(), ALL);
        assert_eq!(statuses(&report), ["passed"; 4]);
        assert!(report.passed());

        let mut second = bench.host(Some(&bench.a));
        let report = bench.run(&mut second);

        assert_eq!(second.ran(), [""; 0]);
        assert_eq!(statuses(&report), ["already"; 4]);
        assert!(report.passed());
    }

    #[test]
    fn the_report_holds_one_entry_per_step_in_order() {
        let bench = Bench::new("run-order");
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::exits(101)]);

        let ids: Vec<&str> = bench
            .run(&mut host)
            .steps
            .iter()
            .map(|step| step.id)
            .collect();

        assert_eq!(ids, ALL);
    }

    #[test]
    fn a_tree_that_changed_makes_every_step_run_again() {
        let bench = Bench::new("run-changed");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        assert_eq!(bench.ran_on(&bench.a), [""; 0], "the receipts hold on `a`");

        // Every receipt is there, and every one is stale.
        assert_eq!(bench.receipted(), ALL);
        assert_eq!(bench.ran_on(&bench.b), ALL);
    }

    #[test]
    fn a_page_that_changed_runs_again_only_the_steps_that_read_it() {
        let base = scratch("run-page");
        let tree = Tree::at(base.join("tree"));
        let receipts = Receipts::new(base.join("receipts"));
        let mut steps = steps();
        steps[1].reads = Reads::Code;
        steps[2].reads = Reads::Engine;
        let ran_on_the_tree = || {
            let bench = Bench {
                receipts: receipts.clone(),
                a: tree.state(),
                b: tree.state(),
            };
            let mut host = bench.host(Some(&bench.a));
            assert!(run_gate(&mut host, &steps, &receipts, false).passed());
            host.ran()
        };
        assert_eq!(ran_on_the_tree(), ALL);

        tree.write("docs/src/page.md", "# A page\n");
        assert_eq!(ran_on_the_tree(), ["format", "docs"], "a page");

        tree.write("xtask/src/new.rs", "pub fn tool() {}\n");
        assert_eq!(ran_on_the_tree(), ["format", "clippy", "docs"], "the tool");

        tree.write("crates/a/src/lib.rs", "pub fn other() {}\n");
        assert_eq!(ran_on_the_tree(), ALL, "the engine");
    }

    #[test]
    fn a_page_written_while_a_step_that_does_not_read_it_runs_leaves_its_receipt() {
        let base = scratch("run-page-meanwhile");
        let tree = Tree::at(base.join("tree"));
        let a = tree.state();
        tree.write("docs/src/page.md", "# A page\n");
        let bench = Bench {
            receipts: Receipts::new(base.join("receipts")),
            a,
            b: tree.state(),
        };
        let mut steps = steps();
        steps[1].reads = Reads::Code;
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::exits(0).leaving(Some(&bench.b))]);

        run_gate(&mut host, &steps, &bench.receipts, false);

        assert_eq!(bench.receipted(), ALL);
    }

    #[test]
    fn a_step_whose_command_changed_runs_alone() {
        let bench = Bench::new("run-args");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let mut steps = steps();
        steps[1].args.push("--locked".to_owned());
        let mut host = bench.host(Some(&bench.a));

        let report = run_gate(&mut host, &steps, &bench.receipts, false);

        assert_eq!(host.ran(), ["clippy"]);
        assert_eq!(
            statuses(&report),
            ["already", "passed", "already", "already"]
        );
    }

    #[test]
    fn a_failure_stops_the_gate_and_the_next_run_resumes_there() {
        let bench = Bench::new("run-resumed");
        let mut host = bench.host(Some(&bench.a)).script("tests", [Run::exits(1)]);

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ["format", "clippy", "tests"]);
        assert_eq!(statuses(&report), ["passed", "passed", "failed", "not run"]);
        assert!(!report.passed());
        assert_eq!(bench.receipted(), ["format", "clippy"]);
        assert_eq!(bench.ran_on(&bench.a), ["tests", "docs"]);
    }

    #[test]
    fn a_step_whose_tree_changed_under_it_passes_and_proves_nothing_of_either_state() {
        let bench = Bench::new("run-moving");

        for (case, next_is_b, expected) in [
            (
                "then the state after",
                true,
                ["format", "clippy"].as_slice(),
            ),
            (
                "then the state before",
                false,
                ["clippy", "tests", "docs"].as_slice(),
            ),
        ] {
            for id in ALL {
                bench.receipts.forget(id).expect("forget a receipt");
            }
            let mut host = bench
                .host(Some(&bench.a))
                .script("clippy", [Run::exits(0).leaving(Some(&bench.b))]);

            let report = bench.run(&mut host);

            assert_eq!(statuses(&report), ["passed"; 4]);
            assert!(report.passed());
            assert_eq!(bench.receipted(), ["format", "tests", "docs"]);
            // The steps after the change ran on `b`, those before it on `a`.
            let next = if next_is_b { &bench.b } else { &bench.a };
            assert_eq!(bench.ran_on(next), expected, "{case}");
        }
    }

    #[test]
    fn a_step_that_passed_then_failed_runs_again() {
        let bench = Bench::new("run-fresh-failure");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::exits(101)]);

        let report = run_gate(&mut host, &steps(), &bench.receipts, true);

        assert_eq!(
            statuses(&report),
            ["passed", "failed", "not run", "not run"]
        );
        assert_eq!(bench.receipts.read("clippy"), None);
        assert_eq!(bench.ran_on(&bench.a), ["clippy"]);
    }

    #[test]
    fn a_receipt_is_gone_before_its_step_runs() {
        let bench = Bench::new("run-interrupted");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let mut host = bench.host(Some(&bench.a));

        run_gate(&mut host, &steps(), &bench.receipts, true);

        // A gate killed in the middle of a step must leave no proof it passed.
        assert_eq!(host.ran(), ALL);
        assert_eq!(host.ran_with_receipt, [""; 0]);
    }

    #[test]
    fn a_fresh_gate_runs_everything_and_leaves_receipts() {
        let bench = Bench::new("run-fresh");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let mut host = bench.host(Some(&bench.a));

        let report = run_gate(&mut host, &steps(), &bench.receipts, true);

        assert_eq!(host.ran(), ALL);
        assert_eq!(statuses(&report), ["passed"; 4]);
        assert_eq!(bench.receipted(), ALL);
        assert_eq!(bench.ran_on(&bench.a), [""; 0]);
    }

    #[test]
    fn a_tree_that_cannot_be_read_runs_everything_and_leaves_no_receipt() {
        let bench = Bench::new("run-unreadable");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let mut host = bench.host(None);

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ALL);
        assert!(report.passed());
        assert_eq!(bench.receipted(), [""; 0]);
    }

    #[test]
    fn a_tree_read_no_more_after_a_step_runs_all_that_follows() {
        let bench = Bench::new("run-unreadable-after");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        bench.receipts.forget("clippy").expect("forget a receipt");
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::exits(0).leaving(None)]);

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ["clippy", "tests", "docs"]);
        assert!(report.passed());
        assert_eq!(bench.receipted(), ["format"]);
    }

    #[test]
    fn receipts_that_cannot_be_written_do_not_fail_the_gate() {
        let base = scratch("run-unwritable");
        write_file(&base.join("file"), "");
        let bench = Bench::with_receipts(&base, base.join("file/gate"));

        assert_eq!(bench.ran_on(&bench.a), ALL);
        assert_eq!(bench.ran_on(&bench.a), ALL, "nothing was kept");
    }

    #[test]
    fn a_malformed_receipt_makes_its_step_run() {
        let bench = Bench::new("run-malformed");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let file = scratch_receipt("run-malformed", "clippy");
        fs::write(file, "fingerprint = ").expect("damage the receipt");

        assert_eq!(bench.ran_on(&bench.a), ["clippy"]);
        assert_eq!(bench.receipted(), ALL);
    }

    #[test]
    fn a_receipt_that_cannot_be_deleted_nor_read_does_not_fail_the_gate() {
        let bench = Bench::new("run-undeletable");
        let file = scratch_receipt("run-undeletable", "clippy");
        fs::create_dir_all(file).expect("make a folder in the receipt's place");
        let mut host = bench.host(Some(&bench.a));

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ALL);
        assert!(report.passed(), "{:?}", statuses(&report));
    }

    /// Runs on a host that holds a receipt locked until the step `clippy` starts.
    #[cfg(windows)]
    struct LockedReceipt {
        host: ScriptedHost,
        lock: Option<fs::File>,
    }

    #[cfg(windows)]
    impl Host for LockedReceipt {
        fn state(&mut self) -> anyhow::Result<TreeState> {
            self.host.state()
        }

        fn run(&mut self, step: &Step) -> anyhow::Result<i32> {
            if step.id == "clippy" {
                self.lock = None;
            }
            self.host.run(step)
        }

        fn take_test_report(&mut self) -> Option<String> {
            self.host.take_test_report()
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_step_that_fails_after_its_receipt_was_locked_runs_again() {
        use std::os::windows::fs::OpenOptionsExt;

        let bench = Bench::new("run-locked");
        assert_eq!(bench.ran_on(&bench.a), ALL);
        let lock = fs::File::options()
            .read(true)
            .share_mode(0)
            .open(scratch_receipt("run-locked", "clippy"))
            .expect("lock the receipt, as an antivirus does");
        let mut host = LockedReceipt {
            host: bench
                .host(Some(&bench.a))
                .script("clippy", [Run::exits(101)]),
            lock: Some(lock),
        };

        let report = run_gate(&mut host, &steps(), &bench.receipts, true);
        drop(host);

        assert_eq!(statuses(&report)[1], "failed");
        assert_eq!(bench.ran_on(&bench.a), ["clippy"]);
    }

    /// Returns the file of a receipt of the bench `name`.
    fn scratch_receipt(name: &str, id: &str) -> PathBuf {
        Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("gate")
            .join(name)
            .join("receipts")
            .join(format!("{id}.toml"))
    }

    #[test]
    fn an_unstable_test_lets_the_gate_pass_and_stays_listed() {
        let bench = Bench::new("run-unstable");
        let mut host = bench.host(Some(&bench.a)).script(
            "tests",
            [
                Run::exits(100).reporting(failed_under_load()),
                Run::exits(0).reporting(alone(&[true; 3])),
            ],
        );

        let report = bench.run(&mut host);

        assert_eq!(statuses(&report), ["passed"; 4]);
        assert_eq!(report.steps[2].unstable, [flaky()]);
        assert_eq!(host.ran(), ["format", "clippy", "tests", "tests", "docs"]);
        let mut rerun = steps().remove(2);
        rerun.args.extend(
            [
                "--no-fail-fast",
                "--test-threads",
                "1",
                "--stress-count",
                "3",
                "-E",
                "(binary_id(=flaky) & test(=tests::fails))",
            ]
            .map(str::to_owned),
        );
        assert_eq!(host.ran[3], rerun);

        let mut next = bench.host(Some(&bench.a));
        let report = bench.run(&mut next);
        assert_eq!(next.ran(), [""; 0]);
        assert_eq!(statuses(&report), ["already"; 4]);
        assert_eq!(report.steps[2].unstable, [flaky()]);
    }

    #[test]
    fn a_rerun_is_judged_by_its_report_whatever_its_exit_code() {
        let bench = Bench::new("run-rerun-exit");
        let mut host = bench.host(Some(&bench.a)).script(
            "tests",
            [
                Run::exits(100).reporting(failed_under_load()),
                Run::exits(100).reporting(alone(&[true; 3])),
            ],
        );
        assert!(bench.run(&mut host).passed());

        let mut host = bench.host(Some(&bench.b)).script(
            "tests",
            [
                Run::exits(100).reporting(failed_under_load()),
                Run::exits(0).reporting(alone(&[true, false, true])),
            ],
        );
        assert!(!bench.run(&mut host).passed());
    }

    #[test]
    fn a_tree_that_changed_around_a_rerun_leaves_no_receipt() {
        let bench = Bench::new("run-rerun-moving");

        for during_rerun in [false, true] {
            let mut first = Run::exits(100).reporting(failed_under_load());
            let mut rerun = Run::exits(0).reporting(alone(&[true; 3]));
            if during_rerun {
                rerun = rerun.leaving(Some(&bench.b));
            } else {
                first = first.leaving(Some(&bench.b));
            }
            let mut host = bench.host(Some(&bench.a)).script("tests", [first, rerun]);

            assert!(bench.run(&mut host).passed());

            assert_eq!(
                bench.receipts.read("tests"),
                None,
                "changed during the rerun: {during_rerun}"
            );
        }
    }

    #[test]
    fn a_test_that_fails_alone_fails_the_gate_by_its_name() {
        let bench = Bench::new("run-failing-alone");

        for (what, rerun) in [
            (
                "one failure in three",
                Run::exits(100).reporting(alone(&[true, true, false])),
            ),
            (
                "two runs only",
                Run::exits(0).reporting(alone(&[true, true])),
            ),
            ("no report", Run::exits(0)),
            ("a report cut short", Run::exits(0).reporting("<testsuites")),
            ("a rerun that cannot start", Run::cannot_start()),
        ] {
            let mut host = bench.host(Some(&bench.a)).script(
                "tests",
                [Run::exits(100).reporting(failed_under_load()), rerun],
            );

            let report = bench.run(&mut host);

            assert_eq!(statuses(&report)[2..], ["failed", "not run"], "{what}");
            assert_eq!(host.ran()[host.ran().len() - 2..], ["tests"; 2], "{what}");
            assert!(reason(&report, "tests").contains(FLAKY.1), "{what}");
            assert_eq!(bench.receipted(), ["format", "clippy"], "{what}");
        }
    }

    #[test]
    fn a_failed_step_still_lists_the_unstable_tests_it_found() {
        let bench = Bench::new("run-mixed");
        let steady = suite(
            FLAKY.0,
            &[(FLAKY.1, Some("under load")), ("tests::broken", Some("x"))],
        );
        let reruns: String = (0..3)
            .map(|run| {
                suite(
                    &format!("{}@stress-{run}", FLAKY.0),
                    &[(FLAKY.1, None), ("tests::broken", Some("x"))],
                )
            })
            .collect();
        let mut host = bench.host(Some(&bench.a)).script(
            "tests",
            [
                Run::exits(100).reporting(document(&steady)),
                Run::exits(100).reporting(document(&reruns)),
            ],
        );

        let report = bench.run(&mut host);

        assert_eq!(statuses(&report)[2..], ["failed", "not run"]);
        let reason = reason(&report, "tests");
        assert!(reason.contains("tests::broken"), "{reason}");
        assert!(!reason.contains(FLAKY.1), "it did not fail alone: {reason}");
        assert_eq!(report.steps[2].unstable, [flaky()]);
    }

    /// Returns the report of `count` tests that failed, once under each of `binaries`.
    fn many_failures(count: usize, binaries: &[&str], failure: Option<&str>) -> String {
        let names: Vec<String> = (0..count).map(|at| format!("tests::t{at}")).collect();
        let tests: Vec<(&str, Option<&str>)> =
            names.iter().map(|name| (name.as_str(), failure)).collect();
        let suites: String = binaries
            .iter()
            .map(|binary| suite(binary, &tests))
            .collect();
        document(&suites)
    }

    #[test]
    fn a_failure_that_is_not_a_few_tests_is_not_run_again() {
        let bench = Bench::new("run-no-rerun");
        let passing = document(&suite("flaky", &[("tests::passes", None)]));

        for (what, run) in [
            (
                "another exit code",
                Run::exits(101).reporting(failed_under_load()),
            ),
            ("no report", Run::exits(100)),
            (
                "a report cut short",
                Run::exits(100).reporting("<testsuites"),
            ),
            (
                "a report without failure",
                Run::exits(100).reporting(passing),
            ),
            (
                "too many failures",
                Run::exits(100).reporting(many_failures(20, &["flaky"], Some("x"))),
            ),
        ] {
            let mut host = bench.host(Some(&bench.a)).script("tests", [run]);

            let report = bench.run(&mut host);

            assert_eq!(statuses(&report)[2..], ["failed", "not run"], "{what}");
            let runs = host.ran().iter().filter(|&&id| id == "tests").count();
            assert_eq!(runs, 1, "{what}: run again");
            assert_eq!(bench.receipted(), ["format", "clippy"], "{what}");
        }
    }

    #[test]
    fn nineteen_failures_are_run_again() {
        let bench = Bench::new("run-nineteen");
        let stressed = ["flaky@stress-0", "flaky@stress-1", "flaky@stress-2"];
        let mut host = bench.host(Some(&bench.a)).script(
            "tests",
            [
                Run::exits(100).reporting(many_failures(19, &["flaky"], Some("x"))),
                Run::exits(0).reporting(many_failures(19, &stressed, None)),
            ],
        );

        let report = bench.run(&mut host);

        assert!(report.passed());
        assert_eq!(report.steps[2].unstable.len(), 19);
    }

    #[test]
    fn a_step_that_runs_no_test_again_fails_on_the_same_exit_code() {
        let bench = Bench::new("run-other-step");
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::exits(100).reporting(failed_under_load())]);

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ["format", "clippy"]);
        assert_eq!(
            statuses(&report),
            ["passed", "failed", "not run", "not run"]
        );
    }

    #[test]
    fn a_command_that_cannot_start_fails_its_step() {
        let bench = Bench::new("run-cannot-start");
        let mut host = bench
            .host(Some(&bench.a))
            .script("clippy", [Run::cannot_start()]);

        let report = bench.run(&mut host);

        assert_eq!(host.ran(), ["format", "clippy"]);
        assert_eq!(
            statuses(&report),
            ["passed", "failed", "not run", "not run"]
        );
        assert_eq!(bench.receipted(), ["format"]);
    }
}

mod gate_nextest_profile {
    use super::*;

    #[test]
    fn the_gate_profile_stops_at_the_failures_too_many_to_run_again_and_writes_a_report() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask has a parent directory");
        let text = fs::read_to_string(root.join(".config/nextest.toml")).expect("read the config");
        let config: toml::Table = toml::from_str(&text).expect("parse the config");

        let gate = config["profile"]
            .get("gate")
            .expect(".config/nextest.toml holds no `gate` profile");

        let max_fail = gate["fail-fast"]["max-fail"].as_integer();
        assert_eq!(max_fail, i64::try_from(MAX_FAILURES).ok());
        let report = gate["junit"]["path"].as_str();
        assert!(report.is_some_and(|path| !path.is_empty()), "no report");
    }
}

mod what_the_steps_read {
    use super::*;
    use xtask::lint::{has_extension, read_text, rel, repo_root, strip_rust_comments, walk_files};

    /// Returns what `code` may read out of its package, and more.
    ///
    /// They are the pieces between quotes that climb folders, climbing left
    /// out, and every piece of a file that climbs apart from them
    /// (`join("../..")`). Code is read as strings are: a lone quote would
    /// turn one into the other.
    fn climbing_paths(code: &str) -> Vec<&str> {
        let pieces = || code.split('"');
        let climbs = code.contains(".ancestors()") || pieces().any(|piece| piece.ends_with(".."));
        let paths = pieces().filter_map(|piece| match piece.rsplit_once("../") {
            Some((_, path)) => Some(path),
            None => climbs.then_some(piece),
        });
        paths.collect()
    }

    /// **The engine reads no page, nor the build tool**: an edit of one runs none of its tests.
    #[test]
    fn no_engine_code_reads_what_its_steps_do_not_cover() {
        let root = repo_root();
        let folders = ["crates", "examples"].map(|folder| root.join(folder));
        let mut problems = Vec::new();
        for file in folders.iter().flat_map(|folder| walk_files(folder)) {
            if !has_extension(&file, "rs") {
                continue;
            }
            let code = strip_rust_comments(&read_text(&file));
            for path in climbing_paths(&code) {
                if !Reads::Engine.covers(path) {
                    problems.push(format!("{}: reads {path}", rel(&root, &file)));
                }
            }
        }
        assert!(
            problems.is_empty(),
            "a test of the build tool reads these, or `Reads::Engine` covers them:\n  {}",
            problems.join("\n  ")
        );
    }

    #[test]
    fn a_path_that_climbs_to_a_page_is_found() {
        let code = "include_str!(\"../../../docs/src/a.md\"); open(\"docs/b.md\"); f(\"../x.rs\");";

        let paths = climbing_paths(code);

        assert_eq!(paths, ["docs/src/a.md", "x.rs"]);
        assert!(!Reads::Engine.covers(paths[0]) && Reads::Engine.covers(paths[1]));
    }

    #[test]
    fn a_page_joined_to_the_root_is_found() {
        let code = "let root = crate_folder.join(\"../..\"); read(root.join(\"docs/src/a.md\"));";

        let paths = climbing_paths(code);

        assert!(
            paths.iter().any(|path| !Reads::Engine.covers(path)),
            "the engine's tests reach the root this way, and this one reads a page: {paths:?}"
        );
    }

    #[test]
    fn a_page_read_after_a_lone_quote_is_found() {
        let code = "let end = find('\"'); include_str!(\"../../../docs/src/a.md\");";

        let paths = climbing_paths(code);

        assert!(
            paths.iter().any(|path| !Reads::Engine.covers(path)),
            "{paths:?}"
        );
    }
}
