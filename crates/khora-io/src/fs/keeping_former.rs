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

//! Writing a file whole over a former one, which is kept beside it.

use std::io;
use std::path::{Path, PathBuf};

use super::temporary::temporary_beside;
use super::{real_path, write_atomic};

/// Writes `bytes` at `path` whole, keeping the file it replaces as [`former_of`] names it.
///
/// A whole file is at `path` at every instant, the former or the new one. One that cannot be
/// kept is told in the log, and `bytes` are written all the same. Makes the file's folder.
///
/// # Errors
///
/// As [`write_atomic`]; the file at `path` and the former one are then as
/// they were.
pub fn write_keeping_former(path: &Path, bytes: &[u8]) -> io::Result<()> {
    in_steps(path, bytes, || {})
}

/// Returns where the file that the one at `path` replaced is kept: `<name>.previous`, beside it.
pub fn former_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".previous");
    path.with_file_name(name)
}

/// Does [`write_keeping_former`], calling `between` between two steps on the disk.
pub(super) fn in_steps(path: &Path, bytes: &[u8], mut between: impl FnMut()) -> io::Result<()> {
    // Beside the file itself, where `path` is a link.
    let target = real_path(path);
    let kept = set_aside(&target).unwrap_or_else(|error| {
        not_kept(&target, &error);
        None
    });
    between();
    if let Err(error) = write_atomic(&target, bytes) {
        kept.inspect(|aside| let_go(aside));
        return Err(error);
    }
    between();
    if let Some(aside) = kept {
        if let Err(error) = std::fs::rename(&aside, former_of(&target)) {
            not_kept(&target, &error);
            let_go(&aside);
        }
    }
    Ok(())
}

/// Gives the file at `path` a second name beside it, which it keeps once `path` is written over.
///
/// Returns that name; `None` with no file there, or one that may not be written over.
fn set_aside(path: &Path) -> io::Result<Option<PathBuf>> {
    let there = std::fs::metadata(path);
    if !there.is_ok_and(|there| there.is_file() && !there.permissions().readonly()) {
        return Ok(None);
    }
    let aside = temporary_beside(path);
    if std::fs::hard_link(path, &aside).is_err() {
        // A file system without hard links.
        let copied = std::fs::copy(path, &aside);
        let copied = copied.and_then(|_| std::fs::File::options().write(true).open(&aside));
        let copied = copied.and_then(|file| file.sync_all());
        copied.inspect_err(|_| let_go(&aside))?;
    }
    Ok(Some(aside))
}

fn let_go(aside: &Path) {
    // A scratch file left is told as one by its name.
    let _ = std::fs::remove_file(aside);
}

fn not_kept(path: &Path, error: &io::Error) {
    let path = path.display();
    log::warn!("{path}: the former file is not kept: {error}");
}
