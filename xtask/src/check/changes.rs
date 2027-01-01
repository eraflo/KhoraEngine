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

//! What a list of changed files touches in the workspace.

use std::collections::BTreeSet;

use crate::gate::Reads;

/// The packages whose tests cover the macros: their own, and those of the crates using each.
const MACROS_TESTED_BY: [&str; 5] = [
    "khora-macros",
    "khora-core",
    "khora-data",
    "khora-lanes",
    "khora-script",
];

/// What changed since the last commit, by what it makes worth checking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The Rust files that stand on disk.
    pub rust_files: Vec<String>,
    /// The workspace's packages with a changed file, whatever its sort.
    pub packages: BTreeSet<String>,
    /// Whether a changed file is one cargo builds or is set up by.
    pub code: bool,
}

impl Changes {
    /// Reads `paths`, relative to the repository's root, `exists` telling which still stand.
    ///
    /// A page or a root file touches `xtask`, whose tests read them. A package
    /// deleted whole is left out: cargo knows it no more.
    pub fn of(paths: &[String], exists: impl Fn(&str) -> bool) -> Self {
        let mut changes = Self::default();
        for path in paths {
            if path.ends_with(".rs") && exists(path) {
                changes.rust_files.push(path.clone());
            }
            changes.code |= Reads::Code.covers(path);
            let Some((folder, package)) = package_folder(path) else {
                changes.packages.insert("xtask".to_owned());
                continue;
            };
            let manifest = format!("{folder}{package}/Cargo.toml");
            if paths.contains(&manifest) && !exists(&manifest) {
                continue;
            }
            if package == "khora-macros" {
                changes.packages.extend(MACROS_TESTED_BY.map(str::to_owned));
            } else {
                changes.packages.insert(package.to_owned());
            }
        }
        changes
    }
}

/// Splits `path` in the folder that holds packages and its package, `None` outside one.
fn package_folder(path: &str) -> Option<(&str, &str)> {
    let folder = ["crates/", "examples/"]
        .into_iter()
        .find(|folder| path.starts_with(folder))?;
    let (package, _) = path[folder.len()..].split_once('/')?;
    Some((folder, package))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `paths`, all on disk.
    fn of(paths: &[&str]) -> Changes {
        let paths: Vec<String> = paths.iter().map(|&path| path.to_owned()).collect();
        Changes::of(&paths, |_| true)
    }

    fn packages(paths: &[&str]) -> Vec<String> {
        of(paths).packages.into_iter().collect()
    }

    #[test]
    fn a_file_touches_the_package_of_its_folder_once() {
        assert_eq!(
            packages(&[
                "crates/khora-io/src/lib.rs",
                "crates/khora-io/tests/it/main.rs",
                "examples/sandbox/src/main.rs",
            ]),
            ["khora-io", "sandbox"]
        );
    }

    #[test]
    fn a_shader_or_an_asset_touches_its_package_without_being_rust() {
        let changes = of(&["crates/khora-infra/src/graphics/shader/shaders/a.wgsl"]);

        assert!(changes.packages.contains("khora-infra"));
        assert!(changes.rust_files.is_empty());
        assert!(changes.code);
    }

    #[test]
    fn a_page_touches_the_build_tool_and_no_code() {
        for page in ["docs/src/index.md", ".agent/engine/RULES.md", "README.md"] {
            let changes = of(&[page]);

            assert_eq!(packages(&[page]), ["xtask"], "{page}");
            assert!(!changes.code, "{page}");
        }
    }

    #[test]
    fn a_deleted_file_is_not_linted_but_its_package_is_tested() {
        let paths = ["crates/khora-core/src/gone.rs".to_owned()];

        let changes = Changes::of(&paths, |_| false);

        assert_eq!(changes.rust_files, [""; 0]);
        assert!(changes.packages.contains("khora-core"));
    }

    #[test]
    fn the_macros_are_tested_with_the_crates_that_use_them() {
        let packages = packages(&["crates/khora-macros/src/lane_io.rs"]);

        for package in ["khora-macros", "khora-data", "khora-lanes", "khora-script"] {
            let tested = packages.iter().any(|tested| tested == package);
            assert!(tested, "{package}: {packages:?}");
        }
    }

    #[test]
    fn a_package_deleted_whole_is_not_selected() {
        let paths = ["Cargo.toml", "src/lib.rs"].map(|file| format!("crates/khora-old/{file}"));

        let changes = Changes::of(&paths, |_| false);

        assert!(
            !changes.packages.contains("khora-old"),
            "cargo refuses `-p` on a package that is gone: {changes:?}"
        );
    }

    #[test]
    fn a_root_file_the_build_tools_tests_read_touches_it() {
        for file in ["Cargo.toml", ".config/nextest.toml", "Assets.toml"] {
            assert_eq!(packages(&[file]), ["xtask"], "{file}");
            assert!(
                of(&[file]).code,
                "{file}: every crate may be built otherwise"
            );
        }
    }
}
