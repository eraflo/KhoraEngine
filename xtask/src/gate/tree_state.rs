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

//! Everything a gate step's result depends on, read at one moment.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use anyhow::{anyhow, ensure, Context, Result};

use super::step::{Reads, Step};

/// The folders whose ignored files count: `.gitignore` leaves out every folder
/// named `debug/`, where cargo would compile a module and a test read a page.
const SOURCE_FOLDERS: [&str; 6] = [
    "crates",
    "xtask",
    "examples",
    "workspace-hack",
    "docs/src",
    ".agent",
];

/// The folders of build products, whose ignored files never count.
const PRODUCT_FOLDERS: [&str; 2] = ["target", "node_modules"];

/// The files a tool also looks for in every folder above the tree.
const INHERITED_FILES: [&str; 4] = [
    ".cargo/config.toml",
    ".cargo/config",
    "rustfmt.toml",
    ".rustfmt.toml",
];

/// The start of the names of the variables a build or a test reads.
const VARIABLE_PREFIXES: [&str; 9] = [
    "CARGO", "RUST", "CLIPPY", "NEXTEST", "KHORA", "WGPU", "VK_", "CFLAGS", "CXXFLAGS",
];

/// The other variables a build reads, by their whole name.
const VARIABLES: [&str; 6] = ["CC", "CXX", "AR", "LDFLAGS", "LIB", "INCLUDE"];

/// How many threads read the tree's files.
const READERS: usize = 8;

/// The variables a git hook sets, which would make git list another tree.
const GIT_REDIRECTIONS: [&str; 5] = [
    "GIT_DIR",
    "GIT_INDEX_FILE",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
];

/// Where a tree's state is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inputs {
    /// The root of the git working tree.
    pub root: PathBuf,
    /// Cargo's home folder, whose configuration applies to every build.
    pub cargo_home: Option<PathBuf>,
    /// The process environment, as names and values.
    pub env: Vec<(String, String)>,
    /// The version text of each tool the steps run.
    pub tools: Vec<String>,
}

/// The files, configuration, environment and tools a step's result depends on.
///
/// Two equal states give every step the same result. Which files git tracks is
/// part of it, the commit is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeState {
    /// The configuration, environment and tools around the tree.
    surroundings: u64,
    /// The digest of each file, by its path.
    files: Vec<(String, u64)>,
}

impl TreeState {
    /// Reads the state of the tree `inputs` names, writing nothing.
    ///
    /// # Errors
    ///
    /// Fails when `git ls-files` cannot list the tree, or a file that exists
    /// cannot be read.
    pub fn read(inputs: &Inputs) -> Result<TreeState> {
        let listed = files(&inputs.root)?;
        let digests = hash_files(&inputs.root, &listed)?;
        let mut hasher = DefaultHasher::new();
        for folder in inputs.root.ancestors().skip(1) {
            for file in INHERITED_FILES {
                hash_content(&folder.join(file), &mut hasher)?;
            }
        }
        if let Some(home) = &inputs.cargo_home {
            for file in ["config.toml", "config"] {
                hash_content(&home.join(file), &mut hasher)?;
            }
        }
        let mut variables: Vec<&(String, String)> = inputs
            .env
            .iter()
            .filter(|(name, _)| is_read_by_a_build(name))
            .collect();
        variables.sort();
        variables.hash(&mut hasher);
        inputs.tools.hash(&mut hasher);
        Ok(Self {
            surroundings: hasher.finish(),
            files: listed
                .into_iter()
                .map(|(path, _)| path)
                .zip(digests)
                .collect(),
        })
    }

    /// Returns the text that identifies `step` run on this state, the same in every process.
    ///
    /// Two states that differ only by files the step does not read give the same.
    pub fn fingerprint(&self, step: &Step) -> String {
        let mut hasher = DefaultHasher::new();
        self.digest(step.reads).hash(&mut hasher);
        (step.id, &step.args, &step.envs).hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    /// Returns the digest of the files `reads` covers, with what surrounds them.
    fn digest(&self, reads: Reads) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.surroundings.hash(&mut hasher);
        for (path, digest) in &self.files {
            if reads.covers(path) {
                digest.hash(&mut hasher);
            }
        }
        hasher.finish()
    }
}

/// Lists the files under `root` a step may depend on, sorted, each once and
/// with whether git tracks it: some tests read only what git tracks.
fn files(root: &Path) -> Result<Vec<(String, bool)>> {
    let ignored = [&["--others", "--ignored", "--"], &SOURCE_FOLDERS[..]].concat();
    let ignored = git_files(root, &ignored)?.into_iter().filter(|file| {
        !file
            .split('/')
            .any(|folder| PRODUCT_FOLDERS.contains(&folder))
    });
    let tracked = git_files(root, &["--cached"])?.into_iter();
    let untracked = git_files(root, &["--others"])?.into_iter();
    let mut files: Vec<(String, bool)> = tracked
        .map(|file| (file, true))
        .chain(untracked.chain(ignored).map(|file| (file, false)))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// Runs `git ls-files` in `root` with `args`, ignored files left out, and returns the paths it lists.
///
/// # Errors
///
/// Fails when git cannot run or refuses, or a name is not UTF-8.
pub fn git_files(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    let mut command = Command::new("git");
    for name in GIT_REDIRECTIONS {
        command.env_remove(name);
    }
    let output = command
        .current_dir(root)
        .args(["ls-files", "-z", "--exclude-standard"])
        .args(args)
        .output()
        .context("cannot run git")?;
    ensure!(
        output.status.success(),
        "git ls-files: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let listed = String::from_utf8(output.stdout).context("a file name is not UTF-8")?;
    Ok(listed.split_terminator('\0').map(str::to_owned).collect())
}

/// Returns the digest of each of `files`, in order: its path, whether git
/// tracks it, and what stands there.
///
/// Read by several threads: opening thousands of small files is mostly waiting,
/// and the gate reads them after each step, on a disk its builds keep busy.
fn hash_files(root: &Path, files: &[(String, bool)]) -> Result<Vec<u64>> {
    let digest = |file: &(String, bool)| {
        let mut hasher = DefaultHasher::new();
        file.hash(&mut hasher);
        hash_content(&root.join(&file.0), &mut hasher)?;
        Ok(hasher.finish())
    };
    let share = files.len().div_ceil(READERS).max(1);
    thread::scope(|scope| {
        let readers: Vec<_> = files
            .chunks(share)
            .map(|files| {
                scope.spawn(move || files.iter().map(digest).collect::<Result<Vec<u64>>>())
            })
            .collect();
        let mut digests = Vec::with_capacity(files.len());
        for reader in readers {
            let read = reader.join().map_err(|_| anyhow!("a reader panicked"))?;
            digests.extend(read?);
        }
        Ok(digests)
    })
}

/// Adds to `hasher` what stands at `path`: a file's bytes, a folder, or nothing.
fn hash_content(path: &Path, hasher: &mut DefaultHasher) -> Result<()> {
    match fs::read(path) {
        Ok(bytes) => (1u8, bytes).hash(hasher),
        Err(error) if is_absent(error.kind()) => 0u8.hash(hasher),
        // A nested checkout counts by its name, a link by where it leads.
        Err(_) if path.is_dir() => (2u8, fs::read_link(path).ok()).hash(hasher),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot read {}", path.display()));
        }
    }
    Ok(())
}

/// Tells whether nothing stands at a path that gave this error.
fn is_absent(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Tells whether a build or a test reads the variable `name`, whatever its case.
fn is_read_by_a_build(name: &str) -> bool {
    let name = name.to_uppercase();
    VARIABLES.contains(&name.as_str())
        || VARIABLE_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}
