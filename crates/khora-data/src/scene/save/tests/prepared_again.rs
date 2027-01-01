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

//! A game read, then landed in a world whose components changed since: prepared again, or not.

use khora_core::script::ScriptValue;

use super::super::{write_game, GameToSave};
use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};
use crate::scene::record::ReportKind;
use crate::scene::{prepare_zone_with, NoLevels, ZoneOpening};

/// Declares in `world` a script's component `name`, of one field `at` of `kind`.
fn declare(world: &mut World, name: &str, kind: FieldKind, default: ScriptValue) {
    let at = PackedField {
        name: "at".to_owned(),
        kind,
        default,
    };
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: name.to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(vec![at]).expect("a valid layout"),
    });
    declared.expect("it registers");
}

/// Declares in `world` a component that names an entity.
fn declare_aim(world: &mut World) {
    let nowhere = world.nowhere_entity().expect("reserved from the start");
    declare(
        world,
        "Aim",
        FieldKind::Entity,
        ScriptValue::Entity(nowhere),
    );
}

/// Returns the entity called "Made" of `zone`.
fn made(world: &World, zone: Option<ZoneId>) -> EntityId {
    let is_it = |one: &EntityId| {
        let called = world.get::<Name>(*one);
        called.is_some_and(|called| called.as_str() == "Made") && world.zone_of(*one) == zone
    };
    world.iter_entities().find(is_it).expect("it is there")
}

/// Returns whom `one` aims at.
fn aimed_at(world: &World, one: EntityId) -> EntityId {
    let key = world.components().key_named("Aim").expect("declared");
    match world.row(one, key).and_then(|row| row.field(0)) {
        Some(ScriptValue::Entity(whom)) => whom,
        held => panic!("{one:?} aims at {held:?}"),
    }
}

/// Returns the game of [`a_save`] saved once the house's "Made" aims at that of zone 3, left.
fn aiming() -> SceneFile {
    let mut save = a_save();
    save.zones[2].asleep = vec![id(103)];
    let mut world = World::new();
    let (prepared, _, zones) = prepare(&mut world, &save.to_file()).expect("it reads");
    land(prepared, &mut world);
    declare_aim(&mut world);
    let whom = world.known_as(id(103)).expect("asleep");
    let one = made(&world, None);
    let key = world.components().key_named("Aim").expect("declared");
    let aimed = ScriptValue::Struct(vec![("at".to_owned(), ScriptValue::Entity(whom))]);
    world
        .add_runtime_component(one, key, &aimed)
        .expect("it aims at no one");
    let game = GameToSave {
        world: &world.photo(),
        level: Some((asset(HOUSE), &file(&trees()))),
        zones: &zones,
        levels: &crate::scene::NoLevels,
    };
    let (file, said) = write_game(game, &CompactEncoding, &NoStamps).expect("written");
    assert_eq!(said, []);
    file
}

/// **A game whose world's components changed since it was read lands as it would have**, each
/// part in its zone, and what names an entity of a zone left finds it once that zone opens.
#[test]
fn a_game_read_before_the_components_changed_lands_whole() {
    let save = aiming();
    for (is_known, changes) in [(false, 0), (false, 1), (true, 0), (true, 1), (false, 2)] {
        let context = format!("`Aim` known: {is_known}, {changes} changes");
        let mut world = World::new();
        if is_known {
            declare_aim(&mut world);
        }
        let (prepared, said, zones) = prepare(&mut world, &save).expect("it reads");
        assert_eq!(said, []);
        for n in 0..changes {
            let name = ["Aim", "Charge"][(n + usize::from(is_known)) % 2];
            match name {
                "Aim" => declare_aim(&mut world),
                name => declare(&mut world, name, FieldKind::Int, ScriptValue::Int(0)),
            }
        }

        land(prepared, &mut world);

        let places = [None, Some(zone(1)), Some(zone(2))];
        let found = places.map(|place| x_of(&world, place, "Made"));
        assert_eq!(found, [10.0, 11.0, 12.0], "{context}");
        assert_eq!(world.entity_count(), 12, "{context}");
        assert_eq!(world.active_zone(), Some(zone(1)), "{context}");
        assert_eq!(world.asleep_count(), 1, "{context}");
        let whom = aimed_at(&world, made(&world, None));
        assert!(world.is_asleep(whom), "{context}");
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let opening = ZoneOpening {
            zone: zone(3),
            level: asset(WOOD),
            file: &file(&trees()),
            sheet: Some(&zones.closed[&zone(3)]),
            had: &zones.met,
            directory: &world.directory(),
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let opened = prepare_zone_with(&catalog, hold, opening, &NoStamps);
        land(opened.expect("it opens").0, &mut world);
        assert_eq!(made(&world, Some(zone(3))), whom, "{context}");
        assert_eq!(world.asleep_count(), 0, "{context}");
    }
}

/// **A game that cannot be prepared again lands nothing and keeps no id**: no one sleeps for it.
#[test]
fn a_game_that_cannot_be_prepared_again_lands_nothing() {
    let save = aiming();
    let mut world = World::new();
    for n in 0..3 {
        let (prepared, _, _) = prepare(&mut world, &save).expect("it reads");
        let name = format!("Charge {n}");
        declare(&mut world, &name, FieldKind::Int, ScriptValue::Int(0));

        let applied = prepared.without_source().commit(&mut world, Identity::Keep);

        assert_eq!(applied.entities, []);
        let kinds: Vec<_> = applied.report.entries.iter().map(|one| &one.kind).collect();
        assert!(
            matches!(kinds[..], [ReportKind::NotLoaded { .. }]),
            "{kinds:?}"
        );
        assert_eq!((world.entity_count(), world.asleep_count()), (0, 0));
        assert_eq!(world.active_zone(), None);
        assert_eq!(world.known_as(id(103)), None);
    }
    let made: Vec<u32> = (0..40).map(|_| world.spawn(()).index).collect();
    assert!(
        made.iter().all(|index| *index < 48),
        "ids were lost: {made:?}"
    );
    let mut other = World::new();
    let (prepared, _, _) = prepare(&mut world, &save).expect("it reads");
    let applied = prepared.commit(&mut other, Identity::Keep);
    assert_eq!(
        (
            applied.entities.len(),
            other.entity_count(),
            other.asleep_count()
        ),
        (0, 0, 0)
    );
}
