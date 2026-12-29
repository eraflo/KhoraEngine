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

//! The travellers a level holds, as it is opened: brought once, and let off its zone.

use super::*;
use crate::ecs::{Member, Parent};
use crate::scene::record::ReportKind;
use crate::scene::{capture_world, lay_stamp};

/// The identity of the traveller called `name`, wherever it was met.
fn met(name: &str) -> PersistentId {
    PersistentId::named(&format!("traveller:{name}"))
}

/// A level holding a tree, 1, and a player, 2, with a bag, 3, beneath it.
fn with_player() -> SceneRecord {
    level(|world| {
        put(world, 1, "Tree", 1.0);
        let player = put(world, 2, "Player", 2.0);
        let bag = put(world, 3, "Bag", 0.5);
        make_traveller(world, player, "player");
        assert!(world.set_parent(bag, Some(player)));
    })
}

/// **A level's player is the game's**, known by its name and not within the zone.
#[test]
fn a_levels_player_is_the_games_and_known_by_its_name() {
    let mut trip = Trip::default();

    assert_eq!(trip.open(zone(1), &with_player(), None), []);

    let player = trip.known(met("player"));
    let bag = trip.called("Bag");
    assert_eq!(trip.name(player).as_deref(), Some("Player"));
    assert_eq!(trip.children(player), bag);
    assert_eq!(trip.world.zone_of(player), None);
    assert_eq!(trip.world.zone_of(bag[0]), None, "it goes along");
    assert_eq!(trip.world.zone_of(trip.at(zone(1), 1)), Some(zone(1)));
    assert_eq!(trip.world.travellers(), [(player, met("player"))]);
}

/// **A player in a folder stands in the world where the level put it**, off the folder.
#[test]
fn a_player_in_a_folder_is_taken_off_it_where_it_stood() {
    let mut trip = Trip::default();
    let record = edited(&with_player(), |world| {
        let folder = put(world, 4, "Folder", 10.0);
        let player = at(world, 2);
        assert!(world.set_parent(player, Some(folder)));
    });

    trip.open(zone(1), &record, None);

    let player = trip.known(met("player"));
    assert!(trip.world.get::<Parent>(player).is_none());
    assert_eq!(trip.x(player), 12.0);
    assert!(trip.children(trip.at(zone(1), 4)).is_empty());
}

/// **A traveller the game ever had is not brought again**, nor what is beneath it, and
/// nothing is said: each level holds its own to be played alone.
#[test]
fn a_traveller_already_met_is_not_brought_again() {
    let mut trip = Trip::default();
    trip.had.insert(met("player"));

    assert_eq!(trip.open(zone(1), &with_player(), None), []);

    assert!(trip.called("Player").is_empty());
    assert!(trip.called("Bag").is_empty(), "its bag is with it");
    assert_eq!(trip.world.entity_count(), 1);
    assert_eq!(trip.called("Tree"), [trip.at(zone(1), 1)]);
}

/// **A traveller without a name is met by what its level calls it**, in every zone.
#[test]
fn a_traveller_without_a_name_is_met_by_what_its_level_calls_it() {
    let record = edited(&with_player(), |world| {
        let player = at(world, 2);
        assert!(world.set_component(player, Traveller::default()));
    });
    let mut trip = Trip::default();

    trip.open(zone(1), &record, None);

    let player = trip.known(id(2));
    assert_eq!(trip.world.travellers(), [(player, id(2))]);
    trip.had.insert(id(2));
    trip.open(zone(2), &record, None);
    assert_eq!(trip.called("Player"), [player]);
    assert_eq!(trip.called("Tree").len(), 2);
}

/// **Two travellers of one name in a level**: the first is brought, the second said.
#[test]
fn a_second_traveller_of_one_name_is_reported_and_not_brought() {
    let record = edited(&with_player(), |world| {
        let twin = put(world, 5, "Twin", 9.0);
        make_traveller(world, twin, "player");
    });
    let mut trip = Trip::default();

    let said = trip.open(zone(1), &record, None);

    let player = trip.known(met("player"));
    assert_eq!(trip.name(player).as_deref(), Some("Player"));
    assert!(trip.called("Twin").is_empty());
    let [twin] = said.as_slice() else {
        panic!("one thing is said, not {said:?}");
    };
    assert_eq!(twin.component.as_deref(), Some("Traveller"));
    assert_eq!(twin.path, "name");
    assert!(matches!(twin.kind, ReportKind::Unusable { .. }), "{twin:?}");
}

/// **A player laid from a stamp is told by what the stamp holds**: its members are known
/// within the traveller, in whichever level it was laid.
#[test]
fn a_player_laid_from_a_stamp_is_known_by_its_name() {
    let stamp = AssetUUID::new_v5("stamps/player.kstamp");
    let hero = level(|world| {
        let body = put(world, 1, "Body", 0.0);
        let hand = put(world, 2, "Hand", 1.0);
        make_traveller(world, body, "player");
        assert!(world.set_parent(hand, Some(body)));
    });
    let mut trip = Trip {
        stamps: Arc::new(Files(BTreeMap::from([(stamp, hero)]))),
        ..Trip::default()
    };
    let mut field = World::new();
    lay_stamp(&mut field, stamp, &*trip.stamps).expect("lays");
    let whole = capture_world(&field).expect("captures");
    let field = collapse(&whole, &*trip.stamps).expect("collapses");
    assert_eq!(field.imprints.len(), 1, "the level holds a link");

    assert_eq!(trip.open(zone(1), &field, None), []);

    let body = trip.known(met("player"));
    let hand = trip.known(PersistentId::within(met("player"), id(2)));
    assert_eq!(trip.children(body), [hand]);
    let member = trip.world.get::<Member>(hand).expect("a member");
    assert_eq!((member.root, member.slot), (body, id(2)));
    assert_eq!([body, hand].map(|one| trip.world.zone_of(one)), [None; 2]);
    trip.had.insert(met("player"));
    trip.open(zone(2), &field, None);
    assert_eq!(trip.world.entity_count(), 2, "it is not laid twice");
}
