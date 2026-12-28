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

//! The driver Git merges scenes and stamps with: `khora-editor merge <base> <ours> <theirs> [<path>]`.

use std::path::{Path, PathBuf};

use khora_sdk::khora_core::scene::SceneFile;
use khora_sdk::khora_data::scene::{
    encoding_named, encoding_of, merge_scenes, read_scene_file, write_scene_file, MergeConflict,
    SceneRecord,
};
use khora_sdk::trust::{FileGuard, FileKind, ProjectTrust, Refusals, TrustStore};
use khora_sdk::user_dirs;

use crate::log_capture::EditorLogCapture;

/// Merges the scene file `args` names third into the one named second, against the one named first.
///
/// `args` is what follows `merge` on the command line; a fourth names the file
/// in its project, whose trust decides how it is read. An empty first file is no
/// common ancestor. The second is written over, in the encoding it had; it is left
/// as it was when anything is refused. No window is opened.
///
/// Returns the exit code Git reads: 0 once merged, 1 with conflicts (each
/// logged as a warning) or a refusal (logged as an error).
pub fn run(args: &[String]) -> i32 {
    // Set already when the tests run it: the first one stands.
    if log::set_boxed_logger(Box::new(EditorLogCapture::new().0)).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let (versions, named) = match args {
        [base, ours, theirs] => ([base, ours, theirs], ours),
        [base, ours, theirs, named] => ([base, ours, theirs], named),
        _ => {
            log::error!("usage: khora-editor merge <base> <ours> <theirs> [<path>]");
            return 1;
        }
    };
    match merge(versions.map(Path::new), Path::new(named)) {
        Ok(conflicts) => {
            for conflict in &conflicts {
                log::warn!("{named}: {conflict}");
            }
            i32::from(!conflicts.is_empty())
        }
        Err(reason) => {
            log::error!("{named} is not merged: {reason}");
            1
        }
    }
}

/// Merges the three files, `ours` written over, and returns what the two sides disagreed on.
fn merge([base, ours, theirs]: [&Path; 3], named: &Path) -> Result<Vec<MergeConflict>, String> {
    let trust = trust_of(named);
    let read =
        |path: &Path| read(path, trust).map_err(|error| format!("{}: {error}", path.display()));
    let (ours_record, encoding) = scene_in(&read(ours)?, "ours")?;
    let (theirs_record, _) = scene_in(&read(theirs)?, "theirs")?;
    let base = match read(base)? {
        bytes if bytes.is_empty() => SceneRecord::default(),
        bytes => scene_in(&bytes, "the common version")?.0,
    };

    let merge = merge_scenes(&base, &ours_record, &theirs_record).map_err(|e| e.to_string())?;
    let encoding =
        encoding_named(&encoding).ok_or_else(|| format!("unknown encoding `{encoding}`"))?;
    let file = write_scene_file(&merge.record, encoding).map_err(|error| error.to_string())?;
    khora_sdk::fs::write_atomic(ours, &file.to_bytes()).map_err(|error| error.to_string())?;
    Ok(merge.conflicts)
}

/// Returns the scene `bytes` hold and the encoding it is in; `side` names it in an error.
fn scene_in(bytes: &[u8], side: &str) -> Result<(SceneRecord, String), String> {
    let file = SceneFile::from_bytes(bytes).map_err(|error| format!("{side}: {error}"))?;
    let record = read_scene_file(&file).map_err(|error| format!("{side}: {error}"))?;
    Ok((record, encoding_of(&file)))
}

/// Returns the bytes of a version Git hands over, a temporary file without an extension.
fn read(path: &Path, trust: ProjectTrust) -> Result<Vec<u8>, String> {
    let name = path.file_name().ok_or("no file is named")?;
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty());
    let folder = folder.unwrap_or(Path::new("."));
    let guard = FileGuard::new(folder, trust.trust(), Refusals::detached());
    let bytes = guard.read_as(name, FileKind::Text);
    bytes.map_err(|error| error.to_string())
}

/// Returns what the user decided of the project the file `named` is in, restricted with none.
fn trust_of(named: &Path) -> ProjectTrust {
    let named: PathBuf = std::env::current_dir().unwrap_or_default().join(named);
    let mut folders = named.ancestors().skip(1);
    let project = folders.find(|folder| folder.join("project.json").is_file());
    let store = TrustStore::new(user_dirs::trust_path(&user_dirs::process_env));
    project
        .and_then(|project| store.decision(project))
        .unwrap_or(ProjectTrust::Restricted)
}
