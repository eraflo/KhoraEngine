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

//! An enum with a variant that catches every name it does not know: each name is
//! still told apart, a snapshot naming a variant by its place.

use super::*;

mod former {
    use super::*;
    #[derive(Deserialize)]
    pub enum Weather {
        #[serde(alias = "Dull")]
        Clear,
        Rain(u8),
        #[serde(other)]
        Unknown,
    }
}
mod today {
    use super::*;
    #[derive(Deserialize)]
    pub enum Weather {
        Clear,
        Dull(u8),
        Rain,
        #[serde(other)]
        Unknown,
    }
}

/// The third variant is `Unknown` in one and `Rain` in the other: a snapshot of
/// the first would read as another weather.
#[test]
fn an_older_name_beside_a_catch_all_variant_changes_the_fingerprint() {
    assert_differ::<former::Weather, today::Weather>("an older name made a variant of its own");
}
