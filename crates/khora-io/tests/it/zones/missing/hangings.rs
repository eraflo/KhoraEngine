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

//! What hung from what is missing: dormant as well, and back on it.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_data::ecs::{Dormant, Light};

use super::super::authors::{above, live};
use super::super::rig::{stand, zone_of_level, Journey};
use super::super::saved::{one_of, save, HOUSE};
use super::{
    assert_dormant, assert_whole_once_back, both, dormant_in, give, known, part, playing_in,
    LANTERN, SWORD, TOWN, WOOD,
};
use crate::stamped_project::asset;

/// What hangs from an imprint, each beside whom it hangs from if that one is there without the
/// stamp: another of these, or the root, `None` for a part.
type Hung = Vec<(PersistentId, Option<PersistentId>)>;

/// Hangs from the imprint of root `root`, in `zone`, some made in play and some of the level:
/// from the root, from its parts, and from those that hang there.
fn hang(journey: &mut Journey, zone: Option<ZoneId>, root: EntityId) -> Hung {
    let [stem, gem] = ["Stem", "Gem"].map(|name| part(journey, root, name));
    let [tree_2, tree_3, lamp] =
        ["Tree 2", "Tree 3", "Lamp"].map(|name| one_of(journey, zone, name));
    let world = journey.world();
    let active = world.active_zone();
    world.set_active_zone(zone);
    let [charm, bead, ribbon, thread] = [
        ("Charm", 41.0),
        ("Bead", 42.0),
        ("Ribbon", 43.0),
        ("Thread", 44.0),
    ]
    .map(|(name, x)| stand(world, name, x));
    world.set_active_zone(active);
    world.add_component(bead, Light::spot()).expect("unlit");
    let hung = [
        (charm, root),
        (bead, charm),
        (ribbon, stem),
        (thread, ribbon),
        (tree_2, root),
        (tree_3, gem),
        (lamp, tree_3),
    ];
    for (one, parent) in hung {
        assert!(world.set_parent(one, Some(parent)));
    }
    journey.walk(tree_3, 45.0);
    let is_part = |one: EntityId| [stem, gem].contains(&one);
    let of = |(one, parent): (EntityId, EntityId)| {
        let parent = (!is_part(parent)).then(|| known(journey, parent));
        (known(journey, one), parent)
    };
    hung.map(of).to_vec()
}

/// **What hung from what is missing is dormant with it, and comes back on it**, every value there:
/// some made in play and some of the level, from the root, from a part, and below those.
#[test]
fn what_hung_from_what_is_missing_comes_back_on_it() {
    let wood = Some(zone_of_level(WOOD));
    // The level of the game itself, the stamp, and the place the imprint is in.
    let cases = [
        (HOUSE, SWORD, None),
        (HOUSE, LANTERN, wood),
        (WOOD, LANTERN, None),
    ];
    for (own, stamp, zone) in cases {
        let context = format!("{stamp} in {zone:?}, the game in {own}");
        let mut journey = playing_in(own);
        if zone.is_some() {
            journey.arrive(WOOD);
        }
        let root = if stamp == SWORD {
            let crate_ = journey.the("Crate");
            give(&mut journey, SWORD, crate_)
        } else {
            journey.the("Lantern")
        };
        let hung = hang(&mut journey, zone, root);
        let root = known(&journey, root);
        let file = save(&mut journey, Some(own));

        let games = both(&journey, &file, own, |game| {
            let tree = one_of(game, zone, "Tree 1");
            game.walk(tree, 50.0);
        });

        let there = &games[0];
        for (one, parent) in &hung {
            let one = assert_dormant(there, *one, stamp);
            // The root of an imprint of a level is not told: its id comes from the stamp.
            let is_told = stamp == SWORD || *parent != Some(root);
            if let Some(parent) = parent.filter(|_| is_told) {
                let held_by = above(there, one).map(|one| known(there, one));
                assert_eq!(held_by, Some(parent), "{context}");
            }
        }
        // With them, the sword itself, or the one that keeps what was said of the lantern.
        assert_eq!(dormant_in(there, zone).len(), hung.len() + 1, "{context}");
        assert_whole_once_back(&journey, games, own, &context);
    }
}

/// **An imprint in the hands of another that is missing is dormant too**, and both are back, one
/// on the other, wherever the bearer went meanwhile.
#[test]
fn an_imprint_hung_from_another_that_is_missing_comes_back_on_it() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give(&mut journey, SWORD, crate_);
    let lantern = give(&mut journey, LANTERN, sword);
    journey.walk(lantern, 12.0);
    let gem = part(&journey, lantern, "Gem");
    journey.walk(gem, 13.0);
    journey.arrive(TOWN);
    let [sword, lantern] = [sword, lantern].map(|one| known(&journey, one));
    let file = save(&mut journey, Some(HOUSE));

    let games = both(&journey, &file, HOUSE, |game| {
        let crate_ = game.the("Crate");
        let town = Some(zone_of_level(TOWN));
        assert!(game.world().move_to_zone(crate_, town));
    });

    let there = &games[0];
    let on = live(there, lantern);
    let dormant = there.engine.world.get::<Dormant>(on).expect("dormant");
    assert!(dormant.needs.contains(&asset(LANTERN)));
    assert_eq!(above(there, on), Some(assert_dormant(there, sword, SWORD)));
    assert_whole_once_back(&journey, games, HOUSE, "one on the other");
}
