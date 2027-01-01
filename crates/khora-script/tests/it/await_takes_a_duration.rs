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

//! `await` takes a duration — a `Duration`, or a `float` of seconds.
//!
//! Anything else is refused by the checker at the line it was written,
//! saying that awaiting an event is not supported yet, instead of compiling
//! into a fault when the body runs.

use crate::support::{build, refused_saying};

/// Returns a behavior whose body is `body`.
fn waiter(body: &str) -> String {
    format!("behavior Waiter {{ async void Wait() {{ {body} }} }}")
}

/// **A duration or a float waits; anything else is refused**, saying what
/// `await` takes and that an event cannot be awaited yet.
#[test]
fn await_of_anything_but_a_duration_is_refused() {
    for waits in [
        "await 0.5s;",
        "Duration d = 1s; await d;",
        "float seconds = 0.25; await seconds;",
    ] {
        build(&waiter(waits));
    }

    for refused in [
        "await true;",
        "await \"soon\";",
        "await this;",
        "await Vec3(0.0, 0.0, 0.0);",
        "await 90deg;",
    ] {
        refused_saying(
            &waiter(refused),
            &[
                "`await` takes a duration",
                "awaiting an event is not supported yet",
            ],
        );
    }
}
