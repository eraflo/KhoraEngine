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

//! What a list of a level's entities becomes, its author and the player having both changed it.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::script::{ErgonType, ScriptValue};
use khora_data::ecs::{
    ComponentProvenance, FieldKind, Name, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, World,
};

use super::rig::{put, zone_of_level, Journey};
use super::saved::{loaded, one_of, save};

const WOOD: &str = "levels/wood.kscene";

/// The component that lists entities.
const WATCH: &str = "Watch";

/// Declares the component in `world`.
fn declare_watch(world: &mut World) {
    let entities = ErgonType::Array(Box::new(ErgonType::Entity));
    let seen = PackedField {
        name: "seen".to_owned(),
        kind: FieldKind::of(&entities),
        default: ScriptValue::Array(Vec::new()),
    };
    let layout = PackedLayout::typed(vec![seen], vec![entities]).expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: WATCH.to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("the name is free");
}

/// Has `watcher` list `seen`.
fn watch(world: &mut World, watcher: EntityId, seen: &[EntityId]) {
    let key = world.components().key_named(WATCH).expect("declared");
    let seen = ScriptValue::Array(seen.iter().copied().map(ScriptValue::Entity).collect());
    let mut row = world.row_mut(watcher, key).expect("it watches");
    row.set_field(0, &seen).expect("the value fits");
}

/// Returns the names of those `watcher` lists, in order.
fn seen(world: &World, watcher: EntityId) -> Vec<&str> {
    let key = world.components().key_named(WATCH).expect("declared");
    let held = world.row(watcher, key).and_then(|row| row.field(0));
    let Some(ScriptValue::Array(seen)) = held else {
        panic!("it lists {held:?}");
    };
    let name = |one: &ScriptValue| match one {
        ScriptValue::Entity(one) => world.get::<Name>(*one).map_or("nobody", Name::as_str),
        other => panic!("no entity: {other:?}"),
    };
    seen.iter().map(name).collect()
}

/// **The entities of a zone are known by other names than its level's**: a list of them is merged
/// by who they are, over the level its author patched, and once more as the zone opens again.
#[test]
fn a_list_of_the_entities_of_a_zone_is_merged() {
    let mut journey = Journey::new();
    journey.levels.author(WOOD, |world| {
        declare_watch(world);
        let trees = [1, 2, 3].map(|n| put(world, n, &format!("Tree {n}"), n as f32));
        let owl = put(world, 4, "Owl", 4.0);
        let key = world.components().key_named(WATCH).expect("declared");
        world
            .add_runtime_component(owl, key, &ScriptValue::Unit)
            .expect("it had none");
        watch(world, owl, &trees[..2]);
    });
    journey.arrive(WOOD);
    let zone = Some(zone_of_level(WOOD));
    let owl = one_of(&journey, zone, "Owl");
    let trees = ["Tree 1", "Tree 3"].map(|name| one_of(&journey, zone, name));
    watch(journey.world(), owl, &trees);
    let file = save(&mut journey, None);
    journey.levels.edit(WOOD, |world| {
        let well = put(world, 7, "Well", 7.0);
        let [first, second, owl] = [1, 2, 4].map(|n| {
            let one = world.entity_with_id(PersistentId::authored(n));
            one.expect("the author's own")
        });
        watch(world, owl, &[well, first, second]);
    });

    let mut again = loaded(&journey, &file, None);

    let expected = ["Well", "Tree 1", "Tree 3"];
    assert_eq!(
        seen(&again.engine.world, one_of(&again, zone, "Owl")),
        expected
    );
    again.leave(WOOD);
    again.arrive(WOOD);
    assert_eq!(
        seen(&again.engine.world, one_of(&again, zone, "Owl")),
        expected
    );
}
