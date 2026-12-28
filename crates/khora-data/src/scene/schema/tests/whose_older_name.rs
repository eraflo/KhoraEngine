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

//! Which variant an older name belongs to is part of an enum's fingerprint: a
//! snapshot names a variant by its place, which moves with it.

use super::*;

mod former {
    use super::*;
    #[derive(Deserialize)]
    pub enum Order {
        #[serde(alias = "Halt")]
        Drift,
        March,
        #[serde(alias = "Stop")]
        Rest,
    }
}
mod today {
    use super::*;
    #[derive(Deserialize)]
    pub enum Order {
        Drift,
        Halt,
        #[serde(alias = "Rest", alias = "Stop")]
        March,
    }
}

/// `March` is the second variant of one and the third of the other: a snapshot
/// of the first would read as another order.
#[test]
fn an_older_name_made_a_variant_changes_the_fingerprint() {
    assert_differ::<former::Order, today::Order>("an older name made a variant of its own");
}
