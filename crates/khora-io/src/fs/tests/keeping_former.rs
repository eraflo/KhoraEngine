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

//! Tests of writing a file whole over a former one, which is kept.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::fs::keeping_former::in_steps;

const NAME: &str = "slot.ksave";

/// A folder with, or without, a file in it called [`NAME`] and the one it replaced.
struct Slot {
    folder: tempfile::TempDir,
}

impl Slot {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder");
        Self { folder }
    }

    /// Returns a slot written with each of `contents` in turn.
    fn written(contents: &[&[u8]]) -> Self {
        let slot = Self::new();
        for bytes in contents {
            write_keeping_former(&slot.path(), bytes).expect("it is written");
        }
        slot
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join(NAME)
    }

    /// Returns what the file holds, `None` for none.
    fn now(&self) -> Option<Vec<u8>> {
        std::fs::read(self.path()).ok()
    }

    /// Returns what the former file holds, `None` for none.
    fn former(&self) -> Option<Vec<u8>> {
        std::fs::read(former_of(&self.path())).ok()
    }

    /// Fails unless the slot holds `now`, `former` before it, and nothing else.
    #[track_caller]
    fn assert_holds(&self, now: &[u8], former: Option<&[u8]>) {
        assert_eq!(self.now().as_deref(), Some(now));
        assert_eq!(self.former().as_deref(), former);
        let mut names = vec![NAME.to_owned()];
        names.extend(former.map(|_| format!("{NAME}.previous")));
        assert_eq!(listed(self.folder.path()), names, "no scratch is left");
    }
}

/// **The former file is beside the new one**, its whole name kept: two files that differ by
/// their extension have two.
#[test]
fn the_former_file_is_named_after_the_whole_name() {
    let folder = Path::new("saves");
    let former = former_of(&folder.join(NAME));
    assert_eq!(former, folder.join("slot.ksave.previous"));
    assert_eq!(former_of(Path::new("slot")), Path::new("slot.previous"));
}

/// **Each write keeps the one before it**, and that one alone; the first has none to keep.
#[test]
fn each_write_keeps_the_one_before() {
    let slot = Slot::written(&[b"first, a longer one"]);
    slot.assert_holds(b"first, a longer one", None);

    write_keeping_former(&slot.path(), b"second").expect("it is written");
    slot.assert_holds(b"second", Some(b"first, a longer one"));

    write_keeping_former(&slot.path(), b"third").expect("it is written");
    slot.assert_holds(b"third", Some(b"second"));
    write_keeping_former(&slot.path(), b"").expect("it is written");
    slot.assert_holds(b"", Some(b"third"));
}

/// The folder of a first write is made.
#[test]
fn a_first_write_makes_its_folder() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let deep = folder.path().join("deep").join("deeper");

    write_keeping_former(&deep.join(NAME), b"first").expect("it is written");

    assert_eq!(listed(&deep), [NAME]);
}

/// **A whole file is there at every step**, the former one or the new one, and goes from one to
/// the other once; what the former one replaced is not lost before.
#[test]
fn a_crash_at_any_step_leaves_a_save() {
    let slot = Slot::written(&[b"first", b"second"]);
    let mut seen = Vec::new();

    in_steps(&slot.path(), b"the third", || {
        let now = slot.now().expect("it is there at every step");
        assert!(now == b"second" || now == b"the third", "{now:?}");
        if now == b"second" {
            let former = slot.former().expect("not lost before the new one is there");
            assert!(former == b"first" || former == b"second", "{former:?}");
        }
        seen.push(now == b"the third");
    })
    .expect("it is written");

    assert!(seen.len() >= 2, "{} steps are told", seen.len());
    assert!(!seen[0], "the former one stands until the new one is whole");
    assert!(seen.is_sorted(), "it never goes back: {seen:?}");
    slot.assert_holds(b"the third", Some(b"second"));
}

/// **A first write has nothing at the name but the whole file**, at every step.
#[test]
fn a_first_write_shows_its_file_whole() {
    let slot = Slot::new();

    in_steps(&slot.path(), b"first", || {
        let now = slot.now();
        assert!(now.as_deref().is_none_or(|now| now == b"first"), "{now:?}");
        assert_eq!(slot.former(), None);
    })
    .expect("it is written");

    slot.assert_holds(b"first", None);
}

/// **A write cut short at any step stops no later one**: what was at the name then is what the
/// next one keeps.
#[test]
fn a_write_after_one_cut_short_keeps_what_stood() {
    for step in 0.. {
        let slot = Slot::written(&[b"first", b"second"]);
        let mut at = 0;
        let cut = catch_unwind(AssertUnwindSafe(|| {
            in_steps(&slot.path(), b"the third", || {
                assert!(at != step, "the power is cut");
                at += 1;
            })
        }));
        if cut.is_ok() {
            assert!(step >= 2, "{step} steps are told");
            return;
        }
        let stood = slot.now().expect("a whole file");
        assert!(stood == b"second" || stood == b"the third", "{stood:?}");

        write_keeping_former(&slot.path(), b"after").expect("it is written");

        assert_eq!(slot.now().as_deref(), Some(&b"after"[..]), "step {step}");
        assert_eq!(slot.former(), Some(stood), "step {step}");
    }
}

/// **A write that fails leaves both files as they were**, and no scratch file.
#[test]
fn a_write_that_fails_leaves_both_files() {
    let slot = Slot::written(&[b"first", b"second"]);
    let mut permissions = std::fs::metadata(slot.path()).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(slot.path(), permissions.clone()).unwrap();
    let written = write_keeping_former(&slot.path(), b"third");
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(slot.path(), permissions).unwrap();
    assert!(written.is_err(), "a read-only file is written over");
    slot.assert_holds(b"second", Some(b"first"));

    // A folder where the file goes.
    let taken = Slot::new();
    std::fs::create_dir(taken.path()).unwrap();
    std::fs::write(taken.path().join("inside"), b"kept").unwrap();
    std::fs::write(former_of(&taken.path()), b"former").unwrap();
    assert!(write_keeping_former(&taken.path(), b"new").is_err());
    let names = [NAME.to_owned(), format!("{NAME}.previous")];
    assert_eq!(listed(taken.folder.path()), names);
    assert_eq!(std::fs::read(taken.path().join("inside")).unwrap(), b"kept");
    assert_eq!(taken.former().as_deref(), Some(&b"former"[..]));
}

/// **A former file that cannot be kept stops no write**: the newest matters most.
#[test]
fn a_former_file_that_cannot_be_kept_stops_no_write() {
    let slot = Slot::new();
    std::fs::write(slot.path(), b"first").unwrap();
    // A folder where the former one goes.
    let former = former_of(&slot.path());
    std::fs::create_dir(&former).unwrap();
    std::fs::write(former.join("inside"), b"kept").unwrap();

    write_keeping_former(&slot.path(), b"second").expect("it is written all the same");

    assert_eq!(slot.now().as_deref(), Some(&b"second"[..]));
    assert_eq!(std::fs::read(former.join("inside")).unwrap(), b"kept");
    let names = [NAME.to_owned(), format!("{NAME}.previous")];
    assert_eq!(listed(slot.folder.path()), names, "no scratch is left");
}
