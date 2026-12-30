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

//! A photo of a world: what the world held at one moment, whatever it does since.

mod by_route;
mod given_back;
mod identities;
pub(super) mod panicking_copies;
pub(super) mod random_play;
pub(super) mod sharing;
mod threads;

use std::collections::BTreeMap;
use std::fmt::Debug;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::script::ScriptValue;

use super::runtime_components::{declare, field, layout, patch, read, slot, write};
use super::{NonCopyableComponent, Position, RenderId, RenderTag, SoaSpeed, Velocity};
use crate::ecs::{
    Children, ColumnTicks, Component, ComponentKey, FieldKind, PackedField, PackedLayout, Parent,
    SemanticDomain, Tick, World,
};

/// Who is in a [`crowd`], and what was declared in it.
#[derive(Clone)]
pub(super) struct Cast {
    /// Its entities, each known by its number.
    pub(super) entities: Vec<EntityId>,
    /// A declared component of two fields, `count` and `text`.
    pub(super) note: ComponentKey,
    /// A declared marker.
    pub(super) mark: ComponentKey,
}

/// The fields `Note` is declared with.
pub(super) fn note_fields() -> Vec<PackedField> {
    vec![
        field("count", FieldKind::Int, ScriptValue::Int(0)),
        field("text", FieldKind::Value, ScriptValue::Str(String::new())),
    ]
}

/// `Note`'s fields declared again: `text` moved, another gained.
pub(super) fn relaid_note() -> PackedLayout {
    layout(vec![
        field("text", FieldKind::Value, ScriptValue::Str(String::new())),
        field("extra", FieldKind::Float, ScriptValue::Float(1.5)),
        field("count", FieldKind::Int, ScriptValue::Int(0)),
    ])
}

/// `Note`'s value on the entity of number `n`.
pub(super) fn note_of(n: i32) -> ScriptValue {
    patch(&[
        ("count", ScriptValue::Int(n.into())),
        ("text", ScriptValue::Str(format!("note {n}"))),
    ])
}

/// An empty world that knows every component of the tests.
pub(super) fn empty_world() -> (World, Cast) {
    let mut world = World::with_identity_seed(7);
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<NonCopyableComponent>(SemanticDomain::Spatial);
    world.register_component::<SoaSpeed>(SemanticDomain::Spatial);
    world.register_component::<RenderId>(SemanticDomain::Render);
    world.register_component::<RenderTag>(SemanticDomain::Render);
    let note = declare(&mut world, "Note", SemanticDomain::Script, note_fields());
    let mark = declare(&mut world, "Mark", SemanticDomain::Script, Vec::new());
    // Watched, so their columns keep a tick per row.
    for key in [ComponentKey::of::<Position>(), note] {
        world.observe(key);
    }
    let entities = Vec::new();
    let cast = Cast {
        entities,
        note,
        mark,
    };
    (world, cast)
}

/// A world of eight entities holding every kind of component over three domains, some
/// parented, some rows left dead by a migration.
pub(super) fn crowd() -> (World, Cast) {
    let (mut world, mut cast) = empty_world();
    for n in 0..8 {
        let entity = world.spawn((Position(n), Velocity(n), RenderId(n)));
        if n % 2 == 0 {
            let name = NonCopyableComponent(format!("number {n}"));
            world.add_component(entity, name).expect("new");
        } else {
            world.add_component(entity, RenderTag).expect("new");
        }
        if n % 3 == 0 {
            let speed = SoaSpeed { x: n as f32 };
            world.add_component(entity, speed).expect("new");
        }
        if n < 6 {
            let noted = world.add_runtime_component(entity, cast.note, &note_of(n));
            noted.expect("new");
        }
        if n % 4 == 1 {
            let marked = world.add_runtime_component(entity, cast.mark, &ScriptValue::Unit);
            marked.expect("new");
        }
        cast.entities.push(entity);
    }
    for (child, parent) in [(1, 0), (2, 0), (3, 1)] {
        let (child, parent) = (cast.entities[child], cast.entities[parent]);
        assert!(world.set_parent(child, Some(parent)));
    }
    (world, cast)
}

/// Writes `entity`'s component `T` into `into`, if it holds one.
fn write_out<T: Component + Debug>(
    world: &World,
    entity: EntityId,
    into: &mut BTreeMap<String, String>,
) {
    if let Some(value) = world.clone_component::<T>(entity) {
        into.insert(std::any::type_name::<T>().to_owned(), format!("{value:?}"));
    }
}

/// Every component `entity` holds, declared ones included, its value written out.
pub(super) fn components_of(world: &World, entity: EntityId) -> BTreeMap<String, String> {
    let mut held = BTreeMap::new();
    write_out::<Position>(world, entity, &mut held);
    write_out::<Velocity>(world, entity, &mut held);
    write_out::<NonCopyableComponent>(world, entity, &mut held);
    write_out::<SoaSpeed>(world, entity, &mut held);
    write_out::<RenderId>(world, entity, &mut held);
    write_out::<RenderTag>(world, entity, &mut held);
    write_out::<Parent>(world, entity, &mut held);
    write_out::<Children>(world, entity, &mut held);
    for vtable in world.components().iter() {
        if let Some(row) = world.declared_row(entity, vtable.key) {
            held.insert(vtable.name.to_string(), format!("{row:?}"));
        }
    }
    held
}

/// The rows of one page: its domain, its signature and the entity of each row.
pub(super) type Rows = (SemanticDomain, Vec<ComponentKey>, Vec<EntityId>);

/// All a world holds: what a photo of it must hold as well.
#[derive(Debug, PartialEq)]
pub(super) struct Held {
    pub(super) count: usize,
    /// The live entities, in the order the world lists them.
    pub(super) entities: Vec<(EntityId, PersistentId)>,
    /// The components of each, in the same order.
    pub(super) components: Vec<BTreeMap<String, String>>,
    /// The rows of each page, in order.
    pub(super) pages: Vec<Rows>,
    /// What a query over two domains yields, in order.
    pub(super) queried: Vec<(EntityId, i32, Option<i32>)>,
    /// Who holds a marker, by the marker's own query.
    pub(super) tagged: Vec<EntityId>,
    /// The domain and the fields of each declared component, by name.
    pub(super) declared: BTreeMap<String, (SemanticDomain, Vec<String>)>,
}

impl Held {
    /// Reads `world` whole, giving an identity to each entity without one.
    pub(super) fn of(world: &World) -> Self {
        let entities: Vec<(EntityId, PersistentId)> = world
            .iter_entities()
            .map(|entity| (entity, world.persistent_id(entity).expect("alive")))
            .collect();
        for (entity, id) in &entities {
            assert!(world.contains(*entity), "{entity:?} is listed");
            assert_eq!(world.entity_with_id(*id), Some(*entity), "known by {id:?}");
        }
        let queried = world.query::<(EntityId, &Position, Option<&RenderId>)>();
        let tagged = world.query::<(EntityId, &RenderTag)>();
        Self {
            count: world.entity_count(),
            components: entities
                .iter()
                .map(|(entity, _)| components_of(world, *entity))
                .collect(),
            entities,
            pages: (world.storage.pages.iter())
                .map(|page| (page.domain, page.keys.to_vec(), page.entities.to_vec()))
                .collect(),
            queried: queried
                .map(|(entity, place, render)| (entity, place.0, render.map(|id| id.0)))
                .collect(),
            tagged: tagged.map(|(entity, _)| entity).collect(),
            declared: (world.components().iter())
                .filter_map(|vtable| {
                    let layout = vtable.columns.packed()?;
                    let fields = layout.fields().iter().map(|field| format!("{field:?}"));
                    Some((vtable.name.to_string(), (vtable.domain, fields.collect())))
                })
                .collect(),
        }
    }
}

/// What a world notes of its rows for its observers and its compaction, page by page.
#[derive(Debug, PartialEq)]
pub(super) struct Upkeep {
    now: Tick,
    pub(super) epochs: [u64; SemanticDomain::COUNT],
    /// The order version, the orphan flag and the ticks of each page.
    pub(super) pages: Vec<(u64, bool, Vec<Option<ColumnTicks>>)>,
    /// The pages waiting for compaction.
    waiting: Vec<u32>,
}

impl Upkeep {
    pub(super) fn of(world: &World) -> Self {
        Self {
            now: world.current_tick(),
            epochs: SemanticDomain::ALL.map(|domain| world.domain_epoch(domain)),
            pages: (world.storage.pages.iter())
                .map(|page| {
                    let ticks = page.keys.iter().map(|key| page.column_ticks(*key).cloned());
                    (page.order(), page.has_orphans, ticks.collect())
                })
                .collect(),
            waiting: world.storage.dirty_pages.iter().copied().collect(),
        }
    }
}

/// Fails unless `world` is what `twin`, played alike and never photographed, is.
#[track_caller]
fn assert_twins(world: &World, twin: &World, context: &str) {
    assert_eq!(
        Held::of(world),
        Held::of(twin),
        "{context}: against its twin"
    );
    let (upkeep, expected) = (Upkeep::of(world), Upkeep::of(twin));
    assert_eq!(upkeep, expected, "{context}: against its twin");
}

/// Compacts `world` until no dead row is left.
pub(super) fn compact(world: &mut World) {
    while world.run_compaction(4) > 0 {}
}
