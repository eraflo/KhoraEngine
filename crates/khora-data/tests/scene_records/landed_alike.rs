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

//! A load prepared off the frame and one prepared on it bring the same: the entities, what
//! they hold, their hierarchy, their zones, and what queries yield, in the same order.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_data::ecs::{
    AudioListener, EntityDirectory, Light, Name, Parent, SemanticDomain, Transform, Traveller,
};
use khora_data::scene::snapshot::{prepare_snapshot, prepare_snapshot_with};
use khora_data::scene::{
    capture_save, compose, prepare, prepare_game, prepare_game_with, prepare_with,
    prepare_zone_with, write_scene_file, NoLevels, NoStamps, Prepared, ZoneOpening,
};

use super::declared_components::{assert_same_rows, declare, mood_fields, state_of};
use super::sample::{sample_world, GUARD};
use super::snapshot::snapshot_of;
use super::*;

/// Returns a world of every shape a load can have: markers, a hierarchy, several domains,
/// declared components, and an entity that holds nothing.
fn every_shape() -> World {
    let (mut world, sample) = sample_world();
    // Neither ties its entity to a stamp's file: none is at hand here.
    world
        .remove_component::<Imprint>(sample.body)
        .expect("held");
    world
        .remove_component::<Member>(sample.guard)
        .expect("held");
    world.spawn(());
    world
}

/// Returns `world`'s record, one entity's components of a domain scattered over two pages.
fn scattered(world: &World) -> SceneRecord {
    let mut record = capture_world(world).expect("captures");
    let named = record
        .pages
        .iter()
        .find(|page| page.components.iter().any(|name| name == "Name") && page.components.len() > 1)
        .expect("a named entity");
    let one = named.rows[0];
    let index = isolate(&mut record, one, "Name");
    let page = &mut record.pages[index];
    let at = page.components.iter().position(|name| name == "Name");
    let at = at.expect("it is named");
    let alone = PageRecord {
        components: vec![page.components.remove(at)],
        rows: page.rows.clone(),
        columns: vec![page.columns.remove(at)],
    };
    record.pages.push(alone);
    record.pages.retain(|page| !page.rows.is_empty());
    record
}

/// Returns a world to load into: empty, or holding entities on pages the load shares.
fn destination(occupied: bool) -> World {
    let mut world = World::with_identity_seed(11);
    if occupied {
        for n in 1..=3 {
            let place = (Transform::identity(), Name::new(format!("there {n}")));
            let entity = world.spawn(place);
            world.set_persistent_id(entity, PersistentId::authored(n));
        }
    }
    world
}

/// Who each of several queries yields, by identity, in the order it does.
fn queried(world: &World) -> Vec<Vec<PersistentId>> {
    let id = |entity: EntityId| world.persistent_id(entity).expect("alive");
    let places = world.query::<(EntityId, &Transform, &Name)>();
    let lit = world.query::<(EntityId, &Light, &Transform)>();
    let heard = world.query::<(EntityId, &AudioListener)>();
    let under = world.query::<(EntityId, &Parent)>();
    vec![
        places.map(|(entity, ..)| id(entity)).collect(),
        lit.map(|(entity, ..)| id(entity)).collect(),
        heard.map(|(entity, _)| id(entity)).collect(),
        under
            .flat_map(|(entity, parent)| [id(entity), id(parent.0)])
            .collect(),
    ]
}

/// The children of each entity that has some, in their order.
fn children(world: &World) -> BTreeMap<PersistentId, Vec<PersistentId>> {
    let id = |entity: EntityId| world.persistent_id(entity).expect("alive");
    let parents = world.query::<(EntityId, &Children)>();
    parents
        .map(|(parent, held)| (id(parent), held.0.iter().copied().map(id).collect()))
        .collect()
}

/// How a load is prepared and committed into a world.
type Load<'l> = &'l dyn Fn(&mut World) -> Applied;

/// Runs both loads, each into a world of its own, and fails unless they bring the same.
#[track_caller]
fn assert_land_alike(what: &str, off_the_frame: Load<'_>, on_it: Load<'_>) {
    for occupied in [false, true] {
        let case = format!("{what}, occupied: {occupied}");
        let (mut world, mut twin) = (destination(occupied), destination(occupied));
        let (applied, expected) = (off_the_frame(&mut world), on_it(&mut twin));

        assert_eq!(applied.report, expected.report, "{case}: the report");
        let ids = |applied: &Applied| -> Vec<PersistentId> {
            applied.entities.iter().map(|(id, _)| *id).collect()
        };
        assert!(!applied.entities.is_empty(), "{case}: nothing landed");
        assert_eq!(ids(&applied), ids(&expected), "{case}: who landed");
        assert_same_world(&twin, &world, &case);
        assert_same_rows(&twin, &world, &[GUARD, &state_of(GUARD)], &case);
        let captured = [&world, &twin].map(|world| capture_world(world).expect("captures"));
        assert_eq!(captured[0], captured[1], "{case}: the captures");
        assert_eq!(children(&world), children(&twin), "{case}: the children");
        assert!(!children(&world).is_empty(), "{case}: a hierarchy landed");
        let (yielded, expected) = (queried(&world), queried(&twin));
        assert_eq!(yielded, expected, "{case}: the queries");
        assert!(yielded.iter().all(|query| !query.is_empty()), "{case}");
        let zones = |world: &World| world.zones().collect::<Vec<_>>();
        assert_eq!(zones(&world), zones(&twin), "{case}: the zones");
    }
}

/// Commits `load`, its entities keeping their identities.
fn land(world: &mut World, load: Prepared) -> Applied {
    load.commit(world, Identity::Keep)
}

#[test]
fn a_load_prepared_off_the_frame_lands_as_one_prepared_on_it() {
    let source = every_shape();
    let record = scattered(&source);
    let holds = |id: &PersistentId| record.pages.iter().any(|page| page.rows.contains(id));
    assert!(
        record.entities.iter().any(|id| !holds(id)),
        "an entity of the record holds nothing"
    );
    let off = |world: &mut World| {
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let load = prepare_with(&catalog, hold, record.clone()).expect("prepares");
        land(world, load)
    };
    let on = |world: &mut World| {
        let load = prepare(world, record.clone()).expect("prepares");
        land(world, load)
    };
    assert_land_alike("a scene", &off, &on);

    let mut world = World::new();
    off(&mut world);
    assert_same_world(&source, &world, "against what was captured");
}

#[test]
fn a_snapshot_prepared_off_the_frame_lands_as_one_prepared_on_it() {
    let file = Arc::new(snapshot_of(&every_shape()));
    let off = |world: &mut World| {
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let load = prepare_snapshot_with(&catalog, hold, Arc::clone(&file)).expect("prepares");
        land(world, load)
    };
    let on = |world: &mut World| {
        let load = prepare_snapshot(world, Arc::clone(&file)).expect("prepares");
        land(world, load)
    };
    assert_land_alike("a snapshot", &off, &on);
}

#[test]
fn a_game_prepared_off_the_frame_lands_as_one_prepared_on_it() {
    let mut playing = every_shape();
    let base = capture_world(&playing).expect("captures");
    playing.spawn((Transform::identity(), Name::new("Made in play")));
    let save = capture_save(&playing, AssetUUID::new(), &base, &NoStamps).expect("saves");
    let record = compose(&base, &save, &NoStamps).expect("composes");
    let off = |world: &mut World| {
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let load = prepare_game_with(&catalog, hold, record.clone()).expect("prepares");
        land(world, load)
    };
    let on = |world: &mut World| {
        let load = prepare_game(world, record.clone()).expect("prepares");
        land(world, load)
    };
    assert_land_alike("a game", &off, &on);
}

/// An opening is prepared on the frame when the world's components changed since it was read.
#[test]
fn an_opening_prepared_off_the_frame_lands_as_one_prepared_on_it() {
    let record = capture_world(&every_shape()).expect("captures");
    let file = write_scene_file(&record, &CompactEncoding).expect("encodes");
    let zone = ZoneId::named("the dungeon");
    let read = |world: &World| {
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let opening = ZoneOpening {
            zone,
            level: AssetUUID::new_v5("levels/dungeon.kscene"),
            file: &file,
            sheet: None,
            had: &BTreeSet::new(),
            directory: &EntityDirectory::default(),
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let (load, _) = prepare_zone_with(&catalog, hold, opening, &NoStamps).expect("prepares");
        load
    };
    let change = |world: &mut World| {
        declare(world, "Unrelated", SemanticDomain::Script, mood_fields());
    };
    let off = |world: &mut World| {
        change(world);
        let load = read(world);
        assert!(load.is_current(world));
        land(world, load)
    };
    let on = |world: &mut World| {
        let load = read(world);
        change(world);
        assert!(!load.is_current(world));
        land(world, load)
    };
    assert_land_alike("an opening", &off, &on);

    let mut world = destination(true);
    let applied = off(&mut world);
    for (_, entity) in applied.entities {
        let of = world.zone_of(entity);
        // The traveller of the level is let off: it is the game's.
        let expected = (world.get::<Traveller>(entity).is_none()).then_some(zone);
        assert_eq!(of, expected, "{entity:?}");
    }
}
