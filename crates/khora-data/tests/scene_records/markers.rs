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

//! What a scene keeps of the components with nothing in them: which entity holds each,
//! whatever else the entities beside it hold.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    ActiveEvents, AudioListener, Collider, EcsMaintenance, FieldKind, PackedLayout, SemanticDomain,
    Transform,
};
use khora_data::scene::{
    capture_save, capture_subtree, compose, lay_stamp, prepare_game, NoStamps,
};

use super::declared_components::{attach, declare, field, field_of};
use super::snapshot::{load_snapshot, snapshot_of};
use super::stamp_sample::{entity as entity_known, id, open, save, Library};
use super::*;

/// A declared component without fields.
const FROZEN: &str = "Frozen";

/// Which markers an entity holds: `ActiveEvents`, `AudioListener` and [`FROZEN`].
type Marks = [bool; 3];

/// The names of a [`Marks`]' three.
const NAMES: [&str; 3] = ["ActiveEvents", "AudioListener", FROZEN];

/// The markers `entity` holds.
fn marks(world: &World, entity: EntityId) -> Marks {
    let frozen = world.components().key_named(FROZEN);
    [
        world.get::<ActiveEvents>(entity).is_some(),
        world.get::<AudioListener>(entity).is_some(),
        frozen.is_some_and(|frozen| world.row(entity, frozen).is_some()),
    ]
}

/// Puts on `entity` the markers of `wanted` it lacks, and takes off the others.
fn mark(world: &mut World, entity: EntityId, wanted: Marks) {
    let held = marks(world, entity);
    match (held[0], wanted[0]) {
        (false, true) => assert!(world.add_component(entity, ActiveEvents).is_ok()),
        (true, false) => assert!(world.remove_component::<ActiveEvents>(entity).is_ok()),
        _ => {}
    }
    match (held[1], wanted[1]) {
        (false, true) => assert!(world.add_component(entity, AudioListener).is_ok()),
        (true, false) => assert!(world.remove_component::<AudioListener>(entity).is_ok()),
        _ => {}
    }
    match (held[2], wanted[2]) {
        (false, true) => attach(world, entity, FROZEN, ScriptValue::Unit),
        (true, false) => {
            let frozen = world.components().key_named(FROZEN).expect("declared");
            assert!(world.remove_component_by_key(entity, frozen));
        }
        _ => {}
    }
    assert_eq!(marks(world, entity), wanted);
}

/// The markers the entities of [`marked_scene`] hold, one of each set and two with none.
const MARKED: [Marks; 6] = [
    [false, false, false],
    [true, false, false],
    [false, true, true],
    [true, true, true],
    [false, false, true],
    [false, false, false],
];

/// Six placed solids, authored, alike but for their [`MARKED`] markers, and one entity
/// holding markers alone.
fn marked_scene() -> (World, Vec<(EntityId, Marks)>) {
    let mut world = World::new();
    declare(&mut world, FROZEN, SemanticDomain::Spatial, Vec::new());
    let mut entities = Vec::new();
    for (n, wanted) in MARKED.into_iter().enumerate() {
        let place = Transform::from_translation(Vec3::new(n as f32, 0.0, 0.0));
        let entity = world.spawn((place, Collider::default()));
        mark(&mut world, entity, wanted);
        entities.push((entity, wanted));
    }
    let alone = world.spawn(());
    mark(&mut world, alone, [false, true, true]);
    entities.push((alone, [false, true, true]));
    for (entity, _) in &entities {
        world.mark_authored(*entity).expect("authored");
    }
    (world, entities)
}

/// The entities by the identity a scene knows them by, each with its markers.
fn identified(world: &World, entities: &[(EntityId, Marks)]) -> Vec<(PersistentId, Marks)> {
    let known = entities.iter();
    known.map(|(e, marks)| (id(world, *e), *marks)).collect()
}

/// Fails unless each entity of `expected` holds exactly its markers in `world`.
fn assert_marked(world: &World, expected: &[(PersistentId, Marks)], what: &str) {
    for (n, (known, wanted)) in expected.iter().enumerate() {
        let found = marks(world, entity_known(world, *known));
        assert_eq!(found, *wanted, "{what}: the markers of entity {n}");
    }
}

/// Fails unless `record` names each marker for the entities holding it, and no other.
fn assert_names_marks(record: &SceneRecord, expected: &[(PersistentId, Marks)]) {
    for (n, (known, wanted)) in expected.iter().enumerate() {
        let named = NAMES.map(|name| slot_of(record, *known, name).is_some());
        assert_eq!(named, *wanted, "the markers written for entity {n}");
    }
}

/// How many pages of `world` hold rows left behind.
fn pages_to_compact(world: &mut World) -> usize {
    let mut maintenance = EcsMaintenance::with_budget(usize::MAX);
    maintenance.tick(world);
    maintenance.last_compacted_count()
}

#[test]
fn a_scene_keeps_each_entity_its_markers() {
    let (src, entities) = marked_scene();
    let expected = identified(&src, &entities);
    assert_names_marks(&capture_world(&src).expect("captures"), &expected);
    for (name, encoding) in every_encoding() {
        let (mut dst, applied) = reload(&src, name, encoding);
        assert!(
            applied.report.entries.is_empty(),
            "{name}: {:?}",
            applied.report
        );
        assert_same_world(&src, &dst, name);
        assert_marked(&dst, &expected, name);
        assert_eq!(pages_to_compact(&mut dst), 0, "{name}: rows left behind");
    }

    let mut dst = World::new();
    load_snapshot(&mut dst, &snapshot_of(&src)).expect("the snapshot loads");
    assert_same_world(&src, &dst, "snapshot");
    assert_marked(&dst, &expected, "snapshot");
    assert_eq!(pages_to_compact(&mut dst), 0, "snapshot: rows left behind");
}

/// An imprint has its stamp's markers, and keeps those put on or taken off it.
#[test]
fn an_imprint_keeps_its_markers_and_its_own_changes() {
    let (mut src, entities) = marked_scene();
    let root = entities[0].0;
    for (entity, _) in &entities[1..6] {
        src.set_parent(*entity, Some(root));
    }
    let members = identified(&src, &entities[1..6]);
    let record = capture_subtree(&src, root).expect("the stamp captures");
    assert_names_marks(&record, &members);
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, record);

    let mut world = World::new();
    declare(&mut world, FROZEN, SemanticDomain::Spatial, Vec::new());
    let imprint = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let within = id(&world, imprint);
    let mut placed: Vec<(PersistentId, Marks)> = members
        .into_iter()
        .map(|(member, marks)| (PersistentId::within(within, member), marks))
        .collect();
    assert_marked(&world, &placed, "instantiated");
    let reopened = open(&save(&world, &library), &library);
    assert_marked(&reopened, &placed, "saved as it came");

    // The first two members trade what they hold; the last takes one it never had.
    placed[0].1 = [false, true, true];
    placed[1].1 = [true, false, false];
    placed[4].1 = [true, false, false];
    for (member, wanted) in &placed {
        let entity = entity_known(&world, *member);
        mark(&mut world, entity, *wanted);
    }
    let reopened = open(&save(&world, &library), &library);
    assert_marked(&reopened, &placed, "saved with its own changes");
}

/// A game save keeps the markers put on and taken off since its scene, and writes nothing
/// for an entity whose markers came back.
#[test]
fn a_game_save_keeps_the_markers_changed_since_its_scene() {
    let (mut world, mut entities) = marked_scene();
    let base = capture_world(&world).expect("captures");
    entities[0].1 = [true, true, true];
    entities[1].1 = [false, false, true];
    entities[3].1 = [false, false, false];
    entities[6].1 = [true, false, true];
    for (entity, wanted) in &entities {
        mark(&mut world, *entity, *wanted);
    }
    let (back, wanted) = entities[2];
    mark(&mut world, back, [false, false, false]);
    mark(&mut world, back, wanted);

    let save = capture_save(&world, AssetUUID::new(), &base, &NoStamps).expect("saves");
    let expected = identified(&world, &entities);
    for unchanged in [2, 4, 5] {
        let known = expected[unchanged].0;
        assert!(
            !super::sheet_edits::touches(&save.sheet, known),
            "entity {unchanged} is as the scene has it"
        );
    }
    let mut dst = World::new();
    let prepared = compose(&base, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut dst, record))
        .expect("the game loads");
    prepared.commit(&mut dst, Identity::Keep);
    assert_marked(&dst, &expected, "the game loaded");
    assert_same_world(&world, &dst, "the game loaded");
}

/// A record whose pages name the markers among their components, one page per set of them,
/// loads: each entity holds exactly the markers its page names.
#[test]
fn an_older_record_with_a_marker_in_its_pages_loads() {
    let (src, entities) = marked_scene();
    let expected = identified(&src, &entities);
    let captured = capture_world(&src).expect("captures");
    let page = |components: &[&str], rows: &[usize]| {
        let rows: Vec<PersistentId> = rows.iter().map(|row| expected[*row].0).collect();
        let column = |name: &&str| {
            let cell = |known: &PersistentId| {
                let (page, column, row) =
                    slot_of(&captured, *known, name).expect("the entity holds it");
                captured.pages[page].columns[column][row].clone()
            };
            rows.iter().map(cell).collect()
        };
        PageRecord {
            components: components.iter().map(|name| (*name).to_owned()).collect(),
            columns: components.iter().map(column).collect(),
            rows,
        }
    };
    let mut older = captured.clone();
    older.pages = vec![
        page(&["Transform"], &[5, 0, 1]),
        page(&["Frozen", "Transform"], &[4, 2, 3]),
        page(&["Frozen"], &[6]),
        page(&["Collider"], &[0, 2, 4, 5]),
        page(&["ActiveEvents", "Collider"], &[3, 1]),
        page(&["AudioListener"], &[2, 6, 3]),
    ];

    for (name, encoding) in every_encoding() {
        let mut dst = World::new();
        let applied = apply(&mut dst, &through(&older, name, encoding), Identity::Keep)
            .unwrap_or_else(|e| panic!("{name}: the older record does not load: {e}"));
        assert!(
            applied.report.entries.is_empty(),
            "{name}: {:?}",
            applied.report
        );
        assert_same_world(&src, &dst, name);
        assert_marked(&dst, &expected, name);
        assert_eq!(pages_to_compact(&mut dst), 0, "{name}: rows left behind");
    }
}

/// [`FROZEN`]'s field, once it has one.
fn depth() -> Vec<khora_data::ecs::PackedField> {
    vec![field("depth", FieldKind::Int, ScriptValue::Int(7))]
}

/// Gives [`FROZEN`] the field [`depth`], or none.
fn relay_out(world: &mut World, deep: bool) {
    let frozen = world.components().key_named(FROZEN).expect("declared");
    let fields = if deep { depth() } else { Vec::new() };
    let layout = PackedLayout::new(fields).expect("a valid layout");
    world.relayout(frozen, layout).expect("declared");
}

/// Loads one form of a scene into a world.
type LoadInto<'a> = Box<dyn Fn(&mut World) + 'a>;

/// A scene saved while a component had no field, or while it had one, gives it to the same
/// entities once the component gained that field or lost it.
#[test]
fn a_scene_saved_before_a_marker_gained_or_lost_its_field_keeps_its_holders() {
    for deep_when_saved in [false, true] {
        let (mut src, entities) = marked_scene();
        relay_out(&mut src, deep_when_saved);
        let expected = identified(&src, &entities);
        let record = capture_world(&src).expect("captures");
        let snapshot = snapshot_of(&src);

        let mut loads: Vec<(&str, LoadInto<'_>)> = vec![(
            "snapshot",
            Box::new(|dst| {
                load_snapshot(dst, &snapshot).expect("the snapshot loads");
            }),
        )];
        for (name, encoding) in every_encoding() {
            let record = through(&record, name, encoding);
            loads.push((
                name,
                Box::new(move |dst| {
                    apply(dst, &record, Identity::Keep).expect("the scene loads");
                }),
            ));
        }
        for (name, load) in loads {
            let what = format!("{name}, saved with a field: {deep_when_saved}");
            let mut dst = World::new();
            let fields = if deep_when_saved { Vec::new() } else { depth() };
            declare(&mut dst, FROZEN, SemanticDomain::Spatial, fields);
            load(&mut dst);
            assert_marked(&dst, &expected, &what);
            for (known, marks) in &expected {
                let value = field_of(&dst, entity_known(&dst, *known), FROZEN, "depth");
                let wanted = (marks[2] && !deep_when_saved).then_some(ScriptValue::Int(7));
                assert_eq!(value, wanted, "{what}: the field's default");
            }
            assert_eq!(pages_to_compact(&mut dst), 0, "{what}: rows left behind");
        }
    }
}

/// The game is loaded into the world its marker changed domain in, where pages still know it.
#[test]
fn a_stamp_and_a_game_load_after_their_marker_changed_domain() {
    let (mut world, entities) = marked_scene();
    let frozen = world.components().key_named(FROZEN).expect("declared");
    world
        .move_component_domain(frozen, SemanticDomain::Audio)
        .expect("declared");

    let base = capture_world(&world).expect("captures");
    let (solid, wanted) = entities[3];
    let stamp = AssetUUID::new();
    let record = capture_subtree(&world, solid).expect("the stamp captures");
    let library = Library::default().with(stamp, record);
    let imprint = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    assert_eq!(marks(&world, imprint), wanted, "the imprint's markers");

    let expected = identified(&world, &entities);
    let save = capture_save(&world, AssetUUID::new(), &base, &NoStamps).expect("saves");
    for (entity, _) in &entities {
        assert!(world.despawn(*entity));
    }
    let prepared = compose(&base, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut world, record))
        .expect("the game loads");
    prepared.commit(&mut world, Identity::Keep);
    assert_marked(&world, &expected, "the game loaded");
}
