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

//! `cargo xtask accept-render`: a drawn image becomes its scene's reference.

use crate::term::print_success;
use anyhow::{Context, Result};
use std::path::Path;
use xtask::accept_render::accept;

/// Accepts the last image drawn of each scene, in order, up to the first that cannot be.
pub fn run(scenes: &[String]) -> Result<()> {
    // Read as it runs: a binary built in another checkout would name that one.
    let manifest = std::env::var("CARGO_MANIFEST_DIR")
        .context("run it as `cargo xtask accept-render <scene>`")?;
    let root = Path::new(&manifest)
        .parent()
        .context("xtask lies in the repository")?;
    for scene in scenes {
        let reference = accept(root, scene)?;
        print_success(&format!("Accepted {}", reference.display()));
    }
    Ok(())
}
