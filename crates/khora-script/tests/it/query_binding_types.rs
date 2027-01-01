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

//! A query binding's type is `Entity`, a component or a component made
//! optional; any other is refused naming the type as written.

use crate::support::{compile_with_engine, errors, importing_engine, listed, refused_with_engine};

const ENGINE: &str = "
component Health { int current; int max; }
";

/// **A binding of an array type is refused naming that type** — never
/// `this`, which is another thing in the language, and in a system one the
/// checker refuses for itself.
#[test]
fn a_binding_of_an_array_type_is_refused_naming_its_type() {
    for main in [
        "behavior Census { void Update(float dt) { foreach (Health h, Health[] hs) { } } }",
        "system Sweep { void Update(float dt) { foreach (Health h, Health[] hs) { } } }",
    ] {
        refused_with_engine(ENGINE, main, &["Health[]"]);
        let outcome = compile_with_engine(ENGINE, main, &[]);
        let found = listed(&importing_engine(main), errors(&outcome));
        assert!(
            found.iter().all(|error| !error.contains("`this`")),
            "no refusal speaks of `this`, which was never written: {found:?}"
        );
    }
}
