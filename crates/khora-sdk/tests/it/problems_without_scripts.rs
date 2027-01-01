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

//! **The problems exist for every application**: a game that never mounts a
//! script still finds the shared `Problems` in its runtime, so the scene's
//! data checks (a camera whose near plane sits at its eye) have somewhere to
//! report.

use crate::rig::{boot, problems, App};
use khora_sdk::Runtime;

/// An engine bootstrapped from an empty runtime, with no script mounted and
/// no frame run, holds `Arc<Problems>` — empty.
#[test]
fn problems_exist_without_scripts() {
    let engine = boot(App::idle(), Runtime::new());

    let problems = problems(engine.runtime());
    assert!(problems.all().is_empty(), "{:?}", problems.all());
}
