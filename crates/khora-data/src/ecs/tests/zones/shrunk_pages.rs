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

//! A page of its own a zone shrank out of, written on again before its dead rows are gone.

use super::*;

/// How many rows give a zone a page of its own here.
const ROWS: usize = 16;

/// More zones than a run of maintenance compacts pages.
const ZONES: u64 = 12;

/// Every zone shrinks to one row in one frame, and spawns one in the next.
#[test]
fn a_page_of_its_own_written_on_as_it_empties_goes_back_to_the_shared_one() {
    let (mut world, _) = empty_world();
    world.set_zone_layout(ROWS);
    let spawn = |world: &mut World, zone: ZoneId, n: i32| {
        world.set_active_zone(Some(zone));
        world.spawn(Position(n))
    };
    let mut groups = Vec::new();
    for of in (0..ZONES).map(zone) {
        let group = (0..ROWS as i32).map(|n| spawn(&mut world, of, n));
        groups.push(group.collect::<Vec<EntityId>>());
    }
    maintain(&mut world, 4);
    assert_eq!(live_rows(&world).len(), groups.len(), "a page a zone");

    for entity in groups.iter().flat_map(|group| &group[1..]) {
        assert!(world.despawn(*entity));
    }
    maintain(&mut world, 1);
    for of in (0..ZONES).map(zone) {
        spawn(&mut world, of, 1);
    }
    maintain(&mut world, 10);
    assert_grouped_by_size(&world, ROWS, "two rows a zone");
    assert_eq!(live_rows(&world).len(), 1, "one page for all");
}
