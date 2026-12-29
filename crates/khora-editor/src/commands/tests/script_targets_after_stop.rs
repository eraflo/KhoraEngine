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
//! **The scripts' own values after Stop**: a behavior points at the entity it was
//! authored to point at, and nothing of what it was observed doing is left.

use khora_sdk::editor_ui::{PropertyEdit, Transport};
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::khora_data::ecs::{
    ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    ScriptRole, SemanticDomain,
};

use super::play_and_stop::{author, editing, found};
use super::*;
use crate::tests::editor_frames::EditorFrames;

/// Registers the behavior `Guard { Entity target; }` and its state companion in `world`,
/// as a script's registration does; returns the key of each.
fn declare_guard(world: &mut GameWorld) -> (ComponentKey, ComponentKey) {
    // No one: the placeholder of an entity field.
    let no_one = ScriptValue::Entity(EntityId {
        index: u32::MAX,
        generation: u32::MAX,
    });
    let behavior = ScriptRole::Behavior {
        module: "ai/guard.erg".to_owned(),
        order: 0,
    };
    let state = ScriptRole::BehaviorState {
        behavior: "Guard".to_owned(),
    };
    let mut register = |name: &str, field: &str, kind, default, provenance, role| {
        let field = PackedField {
            name: field.to_owned(),
            kind,
            default,
        };
        let inner = world.inner_world_mut();
        let key = inner
            .register_runtime_component(RuntimeComponentDecl {
                name: name.to_owned(),
                domain: SemanticDomain::Script,
                provenance,
                resumable: provenance == ComponentProvenance::Runtime,
                layout: PackedLayout::new(vec![field]).expect("a valid layout"),
            })
            .unwrap_or_else(|error| panic!("`{name}` registers: {error}"));
        inner.set_script_role(key, Some(role));
        inner.set_declared_by(key, Some("ai/guard.erg".to_owned()));
        key
    };
    (
        register(
            "Guard",
            "target",
            FieldKind::Entity,
            no_one,
            ComponentProvenance::Authored,
            behavior,
        ),
        register(
            "Guard#state",
            "pending",
            FieldKind::Value,
            ScriptValue::Null,
            ComponentProvenance::Runtime,
            state,
        ),
    )
}

/// **A behavior's target is the same entity after Stop**, retargeted in play or its
/// target despawned there, and its observed state is gone with the play.
#[test]
fn a_behaviors_target_is_the_same_entity_after_stop() {
    let engine = EditorFrames::new();
    let (mut world, state, target) = editing(&engine);
    let (behavior, observed) = declare_guard(&mut world);
    let guard = author(&mut world, "Guard");
    world
        .add_declared_component(guard, "Guard", &[("target", ScriptValue::Entity(target))])
        .expect("the behavior attaches");
    let row = |world: &GameWorld| world.inner_world().declared_row(guard, behavior);
    let (before, authored) = (found(&world), row(&world));
    assert!(authored.is_some(), "premise");

    engine.play(&mut world, &state);
    world.despawn(target);
    let usurper = world.spawn((Transform::identity(), Name::new("Usurper")));
    {
        let mut state = state.lock().expect("the editor state");
        state.push_edit(PropertyEdit::SetDeclaredField {
            entity: guard,
            component: "Guard".to_owned(),
            field: "target".to_owned(),
            value: ScriptValue::Entity(usurper),
        });
        crate::ops::apply_edits(&mut world, &mut state);
    }
    let pending = ("pending".to_owned(), ScriptValue::Entity(usurper));
    (world.inner_world_mut())
        .add_runtime_component(guard, observed, &ScriptValue::Struct(vec![pending]))
        .expect("the observed state attaches");
    assert_ne!(row(&world), authored, "premise");
    engine.press(Transport::Stop, &mut world, &state);

    assert_eq!(found(&world), before);
    assert_eq!(row(&world), authored, "it points elsewhere");
    assert!(
        world.inner_world().holders(observed).is_empty(),
        "what it was observed doing is left"
    );
}
