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

//! A game save as a file: written over the former one, which is kept, and read back checked.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use khora_core::scene::SceneFile;
use khora_data::scene::{SaveFile, SceneFileReadError};

use crate::fs::{former_of, real_path, write_keeping_former};
use crate::serialization::SerializationServiceError;
use crate::trust::{size_cap, FileGuard, FileKind, ReadError, Refusals, Trust};

/// Why the file at a path gives no game save.
#[derive(Debug)]
pub enum SaveUnreadable {
    /// The file could not be read, or was refused.
    File(ReadError),
    /// It is no game save, or not as it was written.
    Content(SceneFileReadError),
    /// It holds no scene file at all: this is what is wrong with it.
    NoSave(String),
}

impl std::fmt::Display for SaveUnreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(error) => write!(f, "{error}"),
            Self::Content(error) => write!(f, "{error}"),
            Self::NoSave(why) => write!(f, "it holds no game save: {why}"),
        }
    }
}

impl std::error::Error for SaveUnreadable {}

/// Reads the game save at `path`, every part checked against its digest.
///
/// # Errors
///
/// [`SerializationServiceError::NotRead`], saying why, and where the former save is when that one
/// reads.
pub fn read_save(path: &Path) -> Result<SceneFile, SerializationServiceError> {
    read_whole(path).map_err(|why| {
        let former = former_beside(path);
        let former = read_whole(&former).is_ok().then_some(former);
        SerializationServiceError::NotRead {
            path: path.to_path_buf(),
            why,
            former,
        }
    })
}

/// Writes `save` at `path`, whole or not at all, the save it replaces kept beside it.
///
/// See [`write_keeping_former`].
///
/// # Errors
///
/// [`SerializationServiceError::NotWritten`], one too large to be read among them; what is at
/// `path` is then as it was.
pub fn write_save(path: &Path, save: &SceneFile) -> Result<(), SerializationServiceError> {
    let bytes = save.to_bytes();
    let (size, cap) = (bytes.len() as u64, size_cap(FileKind::Save, Trust::Save));
    let written = if size > cap {
        // It would take the place of one that reads, and never be read itself.
        let why = format!("the save is {size} bytes, over the {cap} one may be read with");
        Err(io::Error::new(io::ErrorKind::FileTooLarge, why))
    } else {
        write_keeping_former(path, &bytes)
    };
    written.map_err(|error| SerializationServiceError::NotWritten {
        path: path.to_path_buf(),
        error,
    })
}

/// Returns the game save at `path`, every part checked.
fn read_whole(path: &Path) -> Result<SceneFile, SaveUnreadable> {
    // The game named the file itself: where a link leads is where it is, no escape.
    let real = real_path(path);
    let folder = real.parent().filter(|folder| *folder != Path::new(""));
    let folder = folder.unwrap_or(Path::new("."));
    // The one who asked is told, and may mend the file: nothing is held against it.
    let guard = FileGuard::new(folder, Trust::Save, Arc::new(Refusals::new(None, None)));
    let name = real.file_name().unwrap_or_default();
    let bytes = guard.read_as(name, FileKind::Save);
    let file = SceneFile::from_bytes(&bytes.map_err(SaveUnreadable::File)?);
    let file = file.map_err(|error| SaveUnreadable::NoSave(error.to_string()))?;
    SaveFile::read(&file).map_err(SaveUnreadable::Content)?;
    Ok(file)
}

/// Returns where a write at `path` keeps the save it replaces.
fn former_beside(path: &Path) -> PathBuf {
    let real = real_path(path);
    if path.is_symlink() {
        return former_of(&real);
    }
    // In the folder as it was given, under the name the system gave the file.
    let name = real.file_name().or(path.file_name()).unwrap_or_default();
    former_of(&path.with_file_name(name))
}
