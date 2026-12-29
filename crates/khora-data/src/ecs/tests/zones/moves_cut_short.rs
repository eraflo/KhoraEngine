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

//! An entity moved to a zone with all beneath it, a component's `Clone` panicking on the way.

use super::*;
use crate::ecs::tests::photo::panicking_copies::{breaks, fragile};

/// Breaks a move at each clone it makes in turn, then asks again: said done, it is done.
#[test]
fn a_move_cut_short_is_finished_when_asked_again() {
    for spared in 0.. {
        let context = format!("broken after {spared} clones");
        let (mut world, entities) = fragile::<0>();
        for pair in entities.windows(2) {
            assert!(world.set_parent(pair[1], Some(pair[0])));
        }
        let to = Some(zone(1));
        let broken = breaks(spared, || {
            world.move_to_zone(entities[0], to);
        });
        assert!(world.move_to_zone(entities[0], to), "{context}");
        for entity in &entities {
            assert_eq!(world.zone_of(*entity), to, "{context}: {entity:?}");
        }
        if !broken {
            break;
        }
    }
}
