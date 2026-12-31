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

//! Making the last image WARP drew of a scene its reference.

use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};

/// The bytes every PNG file starts with.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Makes the last image WARP drew of `scene` its reference, in the repository at `root`, and returns the reference's path.
///
/// Nothing is drawn: what is accepted is the file a person looked at.
///
/// # Errors
///
/// Fails, and leaves the reference as it was, when `scene` is not a scene's
/// name, was never drawn, or its image is not a PNG file.
pub fn accept(root: &Path, scene: &str) -> Result<PathBuf> {
    let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    ensure!(
        !scene.is_empty() && scene.chars().all(is_plain),
        "{scene:?} is not the name of a scene"
    );
    let drawn = root.join("target/render").join(scene).join("got.png");
    let image = std::fs::read(&drawn).with_context(|| {
        format!(
            "`{scene}` was not drawn: no {}; run its test first",
            drawn.display()
        )
    })?;
    ensure!(
        image.starts_with(PNG_SIGNATURE),
        "{} is not a PNG file; run the test of `{scene}` again",
        drawn.display()
    );
    let reference = root
        .join("crates/khora-sdk/tests/it/reference_images")
        .join(scene)
        .with_extension("png");
    std::fs::write(&reference, image)
        .with_context(|| format!("writing {}", reference.display()))?;
    Ok(reference)
}
