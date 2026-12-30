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

//! When the ids of the zones left are searched for those no one names.

use khora_data::ecs::World;
use khora_data::scene::SleepSweep;

/// Fewer asleep are never searched: they cost less than a photo of the world.
const FEW: usize = 4_096;

/// The search under way for the ids asleep that no one names, and what the last one left.
#[derive(Default)]
pub(super) struct Tidying {
    pub(super) sweep: Option<SleepSweep>,
    /// How many the last one left asleep: as many again must fall asleep for the next.
    left: usize,
}

impl Tidying {
    /// Creates the tidying of `world` that a search just done leaves.
    pub(super) fn done(world: &World) -> Self {
        Self {
            sweep: None,
            left: world.asleep_count(),
        }
    }

    /// Returns whether so many sleep in `world` that a search is worth its cost.
    pub(super) fn is_due(&self, world: &World) -> bool {
        let asleep = world.asleep_count();
        self.sweep.is_none()
            && asleep >= FEW
            && asleep > world.entity_count()
            && asleep >= 2 * self.left
    }
}
