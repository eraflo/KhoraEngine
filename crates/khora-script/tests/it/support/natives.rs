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

//! The functions of the host that scripts under test call.

use khora_script::ergon_fn;

/// Gives a text no literal spells, so that a text joined with it was built
/// while running.
#[ergon_fn(name = "TextTail")]
fn text_tail() -> String {
    "bcd".to_owned()
}

/// Costs far more than an instruction, so that the stretch holding it is the
/// program's costliest.
#[ergon_fn(name = "Wall", cost = 40)]
fn wall() -> i64 {
    1
}
