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

//! When the code was last checked whole, for the hook that ends an agent's turn.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where it is kept, under the repository; `PASSED` of the installer's `lib/session.mjs`.
const PASSED: &str = "target/check/passed";

/// Keeps that a check which began at `began` passed: a file written later has not been read.
///
/// # Errors
///
/// Fails when the file cannot be written.
pub fn note_passed(root: &Path, began: SystemTime) -> io::Result<()> {
    let file = root.join(PASSED);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let since = began.duration_since(UNIX_EPOCH).unwrap_or_default();
    fs::write(file, since.as_millis().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_receipt_holds_when_the_check_began() {
        let root = std::env::temp_dir().join(format!("khora-passed-{}", std::process::id()));
        let began = UNIX_EPOCH + Duration::from_millis(1_234_567);
        note_passed(&root, began).expect("the folder is made");
        let kept = fs::read_to_string(root.join(PASSED));
        fs::remove_dir_all(&root).expect("the folder is removed");
        assert_eq!(kept.expect("the receipt is there"), "1234567");
    }
}
