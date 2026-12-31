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

//! Reconciliations that cannot go through, and the world they leave.

use khora_core::math::Vec3;
use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    Changed, ComponentKey, ComponentProvenance, FieldKind, Name, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, Tick, Transform,
};
use crate::scene::record::Record;
use crate::scene::sheet::tests::{at, edited, id, level, place};
use crate::scene::{apply, Identity};

/// Three named entities, 2 under 1.
fn before() -> SceneRecord {
    level(|world| {
        for n in 1..=3 {
            place(world, n, (Transform::identity(), Name::new("former")));
        }
        let (first, second) = (at(world, 1), at(world, 2));
        assert!(world.set_parent(second, Some(first)));
    })
}

/// [`before`] with a change of every kind: a value, a component, entities
/// gained and lost, a parent.
fn after() -> SceneRecord {
    edited(&before(), |world| {
        let [first, second, third] = [1, 2, 3].map(|n| at(world, n));
        world.get_mut::<Name>(first).expect("named").0 = "new".to_owned();
        world.remove_component::<Transform>(first).expect("placed");
        assert!(world.set_parent(second, None));
        assert_eq!(world.despawn_subtree(third), 1);
        for n in 10..18 {
            let gained = place(world, n, (Transform::identity(), Name::new("gained")));
            assert!(world.set_parent(gained, Some(first)));
        }
    })
}

/// Where `record` holds `component` for entity `n`: the page, the column and the row.
fn cell(record: &SceneRecord, n: u64, component: &str) -> (usize, usize, usize) {
    let found = record.pages.iter().enumerate().find_map(|(at, page)| {
        let column = page.components.iter().position(|name| name == component)?;
        let row = page.rows.iter().position(|row| *row == id(n))?;
        Some((at, column, row))
    });
    found.unwrap_or_else(|| panic!("no `{component}` of {n}"))
}

/// `record` with a pose of entity `n` that does not read.
fn damaged(mut record: SceneRecord, n: u64) -> SceneRecord {
    let (page, column, row) = cell(&record, n, "Transform");
    record.pages[page].columns[column][row] = Record::Str("no pose".to_owned()).into();
    record
}

/// `record` with the names of entity `n`'s page those of a component nobody knows.
fn unknown(mut record: SceneRecord, n: u64) -> SceneRecord {
    let (page, column, _) = cell(&record, n, "Name");
    record.pages[page].components[column] = "NoSuchComponent".to_owned();
    record
}

/// A world of [`before`] somebody edited, watched, its clock past the edits.
struct Running {
    world: World,
    since: Tick,
    seen: SceneRecord,
    entities: HashMap<PersistentId, EntityId>,
}

impl Running {
    fn start() -> Self {
        let mut world = World::new();
        world.observe(ComponentKey::of::<Transform>());
        world.observe(ComponentKey::of::<Name>());
        apply(&mut world, &before(), Identity::Keep).expect("loads");
        let second = at(&world, 2);
        world
            .get_mut::<Transform>(second)
            .expect("placed")
            .translation = Vec3::X;
        let since = world.current_tick();
        world.begin_run();
        world.end_run();
        Self {
            since,
            seen: captured(&world),
            entities: entities(&world),
            world,
        }
    }

    #[track_caller]
    fn assert_untouched(&self, case: &str) {
        let world = &self.world;
        assert_eq!(captured(world), self.seen, "{case}");
        assert_eq!(entities(world), self.entities, "{case}");
        assert_eq!(world.entity_count(), 3, "{case}");
        let placed = world.query::<Changed<Transform>>().since(self.since);
        let named = world.query::<Changed<Name>>().since(self.since);
        let written = (placed.count(), named.count());
        assert_eq!(written, (0, 0), "{case}: something was written");
    }
}

/// Registers the component `name`, which no record holds: the world's components change.
fn declare(world: &mut World, name: &str) {
    let amount = PackedField {
        name: "amount".to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    };
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: name.to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::new(vec![amount]).expect("a valid layout"),
        })
        .expect("the name is free");
}

/// A value that does not read, in either record, wherever it stands: on an entity
/// kept, moved, lost or gained; and a component nobody knows.
#[test]
fn a_refused_reconciliation_leaves_the_world_as_it_was() {
    let cases = [
        ("damaged, moved", before(), damaged(after(), 2)),
        ("damaged, first gained", before(), damaged(after(), 10)),
        ("damaged, last gained", before(), damaged(after(), 17)),
        ("damaged, taken off", damaged(before(), 1), after()),
        ("damaged, lost", damaged(before(), 3), after()),
        ("unknown, gained", before(), unknown(after(), 17)),
        ("unknown, former", unknown(before(), 3), after()),
    ];
    for (case, from, to) in cases {
        let mut running = Running::start();
        let Err(refused) = try_bring(&mut running.world, &from, &to) else {
            panic!("{case}: it went through");
        };
        assert!(!refused.message.is_empty(), "{case}: it says why");
        running.assert_untouched(case);
    }
}

/// Said off the frame, by name: a world is not needed to know it.
#[test]
fn an_unknown_component_is_refused_before_the_world_is_reached() {
    let catalog = World::new().load_catalog();
    let refused = Reconciliation::between(&before(), &unknown(after(), 17), &catalog)
        .expect_err("nobody knows it");
    let message = refused.message;
    assert!(message.contains("NoSuchComponent"), "{message}");
}

#[test]
fn a_reconciliation_made_before_the_components_changed_is_refused() {
    let mut running = Running::start();
    let catalog = running.world.load_catalog();
    let made = Reconciliation::between(&before(), &after(), &catalog).expect("both read");
    declare(&mut running.world, "ReconciledCharge");

    assert!(made.commit(&mut running.world).is_err());
    running.assert_untouched("the components changed");

    bring(&mut running.world, &before(), &after());
    assert_eq!(running.world.entity_count(), 2 + 8, "made again, it lands");
}

/// A hundred refusals of eight entities gained leave the next spawn a small index.
#[test]
fn a_refused_reconciliation_gives_back_every_id() {
    let mut stale = Running::start();
    let catalog = stale.world.load_catalog();
    let made = Reconciliation::between(&before(), &after(), &catalog).expect("both read");
    declare(&mut stale.world, "ReconciledSpark");
    let mut unread = Running::start();
    let broken = damaged(after(), 17);
    for _ in 0..100 {
        assert!(made.clone().commit(&mut stale.world).is_err());
        assert!(try_bring(&mut unread.world, &before(), &broken).is_err());
    }

    for (case, mut running) in [("stale", stale), ("unread", unread)] {
        let spawned = running.world.spawn(Name::new("next"));
        assert!(spawned.index < 32, "{case}: {spawned:?}");
        assert_eq!(running.world.entity_count(), 4, "{case}");
    }
}
