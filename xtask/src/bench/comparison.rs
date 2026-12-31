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

//! A bench on two versions of the code, run seconds apart.

use super::measure::Taken;

/// How many times the other a measure is before it counts as slower.
const SLOWER: f64 = 1.05;

/// A bench as it ran on the former code and on the code of now.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The bench's full name.
    pub name: String,
    /// What it measured on the former code.
    pub before: Taken,
    /// What it measures now.
    pub now: Taken,
}

impl Change {
    /// Returns how many times `before` the bench takes, by their middles.
    pub fn ratio(&self) -> f64 {
        self.now.middle() / self.before.middle()
    }

    /// Returns whether the bench moved by more than noise.
    ///
    /// It did when the bounds of its two measures do not meet, and their
    /// middles are more than 5 % apart.
    pub fn verdict(&self) -> Verdict {
        if is_above(self.now, self.before) {
            Verdict::Slower
        } else if is_above(self.before, self.now) {
            Verdict::Faster
        } else {
            Verdict::Same
        }
    }
}

/// What two measures of a bench say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It takes more than before.
    Slower,
    /// It takes less than before.
    Faster,
    /// Nothing that noise does not explain.
    Same,
}

/// Returns whether `one` is above `other` by more than noise.
fn is_above(one: Taken, other: Taken) -> bool {
    one.low() > other.high() && one.middle() > other.middle() * SLOWER
}
