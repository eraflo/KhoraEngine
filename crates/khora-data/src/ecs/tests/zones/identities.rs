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

//! The identities of a zone taken out: a save knows its entities by them still.

use super::*;
use crate::scene::{apply, capture_world, Identity};

/// The seed of every world here: a replay numbers its entities as the play before it.
const SEED: u64 = 7;

/// A replay opened from the save of a play of the same seed: the numbers held are ahead of
/// those the replay gave.
#[test]
fn an_identity_of_a_zone_out_is_given_to_no_other() {
    let mut played = World::with_identity_seed(SEED);
    for n in 0..3 {
        let entity = played.spawn((Transform::identity(), Name::new(format!("house {n}"))));
        played.persistent_id(entity).expect("alive");
    }
    let save = capture_world(&played).expect("captured");

    let mut world = World::with_identity_seed(SEED);
    world.set_active_zone(Some(zone(1)));
    apply(&mut world, &save, Identity::Keep).expect("loaded");
    world.set_active_zone(None);

    let out = world.take_zone_out(zone(1));
    let held: HashSet<PersistentId> = out.entities().map(|(_, id)| id).collect();
    assert_eq!(held.len(), 3);
    let made = world.spawn(());
    let given = world.persistent_id(made).expect("alive");
    assert!(!held.contains(&given), "{given:?} is of an entity out");
    put_in(&mut world, out);
}

/// Another took one of its identities, as a load of the same level does: it waits, whole,
/// for that one to be gone.
#[test]
fn a_zone_is_refused_while_another_holds_an_identity_of_its_own() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let before = Seen::of(&world);
        let id = world.persistent_id(first[3]).expect("alive");
        let out = world.take_zone_out(zone(1));
        let taker = world.spawn(());
        world.set_persistent_id(taker, id);
        let taken = Seen::of(&world);

        let out = put_in_refused(&mut world, out);
        assert_eq!(entities_of(&out), first, "{rows} rows: handed back");
        assert_eq!(Seen::of(&world), taken, "{rows} rows: nothing changed");
        assert_eq!(world.entity_with_id(id), Some(taker));

        assert!(world.despawn(taker));
        put_in(&mut world, out);
        assert_eq!(Seen::of(&world), before, "{rows} rows: put back");
    }
}
