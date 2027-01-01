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

//! A game attaches a component its scripts declare — a behavior, or a plain
//! script `component` — by name, through `GameWorld::add_declared_component`:
//! the fields it names take their values, the others the declared defaults.

use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::khora_data::ecs::RowError;
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::prelude::math::Vec3;
use khora_sdk::{DeclaredComponentError, EngineCore, GameWorld};

use crate::rig::{boot_setting_up, field, int, until, world_declaring, App, Scratch};
use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_io::script::project_compiler::ProjectCompiler;

const MODULE: &str = "guard.erg";

/// A behavior and a plain component, declared by one module.
const GUARD: &str = "component Loot { int value = 1; }
                     behavior Guard {
                         float speed = 1.5;
                         int hp = 10;
                         void Update(float dt) { hp += 1; }
                     }";

/// `entity`'s row of the declared component `name`, its fields by name.
fn row(world: &GameWorld, entity: EntityId, name: &str) -> Option<Vec<(String, ScriptValue)>> {
    let world = world.inner_world();
    let key = world.components().key_named(name)?;
    world.declared_row(entity, key)
}

fn fields(pairs: &[(&str, ScriptValue)]) -> Vec<(String, ScriptValue)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

/// **A behavior attaches by name**: the field named takes its value, the one
/// left unnamed its declared default.
#[test]
fn a_declared_behavior_attaches_with_its_named_fields_and_defaults_for_the_rest() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    world
        .add_declared_component(entity, "Guard", &[("hp", ScriptValue::Int(3))])
        .expect("`Guard` attaches");

    assert_eq!(
        row(&world, entity, "Guard"),
        Some(fields(&[
            ("speed", ScriptValue::Float(1.5)),
            ("hp", ScriptValue::Int(3)),
        ]))
    );
    assert!(
        world.get_transform(entity).is_some(),
        "the entity keeps what it held"
    );
}

/// **A script's plain component attaches the same way**, every field at its
/// default when none is named.
#[test]
fn a_declared_component_attaches_at_its_defaults_when_no_field_is_named() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    world
        .add_declared_component(entity, "Loot", &[])
        .expect("`Loot` attaches");

    assert_eq!(
        row(&world, entity, "Loot"),
        Some(fields(&[("value", ScriptValue::Int(1))]))
    );
}

/// **A name no script declares** is not declared.
#[test]
fn a_name_no_script_declares_is_not_declared() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    assert_eq!(
        world.add_declared_component(entity, "Sentry", &[]),
        Err(DeclaredComponentError::NotDeclared("Sentry".to_owned()))
    );
}

/// **A Rust component's name is not declared**: it has no declared fields —
/// `add_component` attaches it.
#[test]
fn a_rust_components_name_is_not_declared() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    assert_eq!(
        world.add_declared_component(entity, "Transform", &[]),
        Err(DeclaredComponentError::NotDeclared("Transform".to_owned()))
    );
}

/// **A field that refuses its value attaches nothing**: neither that field
/// nor the others named beside it.
#[test]
fn a_refused_field_value_attaches_nothing() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    let attached = world.add_declared_component(
        entity,
        "Guard",
        &[
            ("speed", ScriptValue::Float(2.0)),
            ("hp", ScriptValue::Str("many".to_owned())),
        ],
    );

    assert!(
        matches!(
            attached,
            Err(DeclaredComponentError::Refused(RowError::Field(ref error))) if error.field == "hp"
        ),
        "{attached:?}"
    );
    assert_eq!(row(&world, entity, "Guard"), None, "nothing attached");
}

/// **A field the component does not have is refused**, and nothing attached.
#[test]
fn a_field_the_component_does_not_have_is_refused() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    assert_eq!(
        world.add_declared_component(entity, "Guard", &[("armour", ScriptValue::Int(1))]),
        Err(DeclaredComponentError::Refused(RowError::UnknownField {
            field: "armour".to_owned()
        }))
    );
    assert_eq!(row(&world, entity, "Guard"), None, "nothing attached");
}

/// **A dead entity is refused.**
#[test]
fn attaching_to_a_dead_entity_is_refused() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());
    assert!(world.despawn(entity));

    assert_eq!(
        world.add_declared_component(entity, "Guard", &[]),
        Err(DeclaredComponentError::Refused(RowError::NoSuchEntity(
            entity
        )))
    );
}

/// **A component already held is refused**, the row it holds untouched.
#[test]
fn attaching_a_component_already_held_is_refused_and_keeps_the_row() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());
    world
        .add_declared_component(entity, "Guard", &[("hp", ScriptValue::Int(3))])
        .expect("`Guard` attaches");

    assert_eq!(
        world.add_declared_component(entity, "Guard", &[("hp", ScriptValue::Int(7))]),
        Err(DeclaredComponentError::Refused(RowError::AlreadyAttached))
    );
    assert_eq!(
        row(&world, entity, "Guard"),
        Some(fields(&[
            ("speed", ScriptValue::Float(1.5)),
            ("hp", ScriptValue::Int(3)),
        ]))
    );
}

/// **A behavior's state companion is the engine's to write**: a game cannot
/// attach `Guard#state` by name, as if it were a component a script declares.
#[test]
fn a_behaviors_state_companion_cannot_be_attached_by_name() {
    let mut world = world_declaring(MODULE, GUARD);
    let entity = world.spawn(Transform::identity());

    assert_eq!(
        world.add_declared_component(entity, "Guard#state", &[]),
        Err(DeclaredComponentError::NotDeclared(
            "Guard#state".to_owned()
        ))
    );
    assert_eq!(row(&world, entity, "Guard#state"), None, "nothing attached");
}

/// **A behavior no script declares any more is not declared**: its module
/// recompiled without it, it stays registered with its rows, orphaned — but a
/// game attaching it by name would attach a behavior nothing runs.
#[test]
fn an_orphaned_behavior_is_not_declared() {
    let project = Scratch::with_scripts("declared-components", &[(MODULE, GUARD)]);
    let scripts = project.assets().join("scripts");
    let compiler = ProjectCompiler::default();
    let mut state = DeclaredComponents::default();
    let mut world = GameWorld::new();
    let first = compiler.compile_all(&scripts);
    assert_eq!(first.reloads.len(), 1);
    apply_declarations(world.inner_world_mut(), &mut state, &first.declarations);

    project.write_script(MODULE, "component Loot { int value = 1; }");
    let second = compiler.compile_all(&scripts);
    assert_eq!(second.reloads.len(), 1);
    let report = apply_declarations(world.inner_world_mut(), &mut state, &second.declarations);
    assert!(
        report.orphaned.contains(&"Guard".to_owned()),
        "`Guard` is orphaned: {report:?}"
    );
    let entity = world.spawn(Transform::identity());

    assert_eq!(
        world.add_declared_component(entity, "Guard", &[]),
        Err(DeclaredComponentError::NotDeclared("Guard".to_owned()))
    );
}

// ─── Attached in setup, run once played ─────────────────────────────────────

/// Boots a game running the project's scripts, whose setup spawns an entity at `at` and attaches
/// `behavior` to it, its `speed` at 2.
fn game_attaching(
    project: &Scratch,
    behavior: &'static str,
    at: Vec3,
) -> (EngineCore<App>, EntityId) {
    boot_setting_up(App::idle(), project.mounted(), move |world, _| {
        let entity = world.spawn(Transform::from_translation(at));
        let speed = [("speed", ScriptValue::Float(2.0))];
        let attached = world.add_declared_component(entity, behavior, &speed);
        attached.expect("setup attaches what the mounted scripts declare");
        entity
    })
}

/// **A behavior attached in setup runs every frame once played**, with the
/// value setup gave the field it named — not the declared default — and its
/// writes land in its row frame after frame.
#[test]
fn a_behavior_attached_in_setup_runs_every_frame_with_the_field_setup_named() {
    let project = Scratch::with_scripts(
        "declared-in-setup",
        &[(
            "mover.erg",
            "behavior Mover {
             float speed = 1.5;
             int ticks = 0;
             float travelled = 0.0;
             void Update(float dt) { ticks += 1; travelled += speed; }
         }",
        )],
    );
    let (mut engine, entity) = game_attaching(&project, "Mover", Vec3::ZERO);

    until(&mut engine, "`Mover` to run three frames", |engine| {
        int(engine, entity, "Mover", "ticks") >= Some(3)
    });

    let ticks = int(&mut engine, entity, "Mover", "ticks").expect("it ran");
    assert_eq!(
        field(&mut engine, entity, "Mover", "speed"),
        Some(ScriptValue::Float(2.0)),
        "the value setup named"
    );
    assert_eq!(
        field(&mut engine, entity, "Mover", "travelled"),
        Some(ScriptValue::Float(2.0 * ticks as f32)),
        "every frame ran at the speed setup named"
    );
}

/// **A field setup leaves unnamed takes what `OnSpawn` computes**, starting
/// from its registered default, while the field setup named keeps its value.
#[test]
fn a_field_setup_leaves_unnamed_takes_what_on_spawn_computes() {
    let project = Scratch::with_scripts(
        "declared-in-setup",
        &[(
            "homing.erg",
            "behavior Homing {
             float speed = 1.5;
             Vec3 home;
             int ticks = 0;
             void OnSpawn() { home = Position(); }
             void Update(float dt) { ticks += 1; }
         }",
        )],
    );
    let at = Vec3::new(3.0, 4.0, 5.0);
    let (mut engine, entity) = game_attaching(&project, "Homing", at);

    until(&mut engine, "`Homing` to run", |engine| {
        int(engine, entity, "Homing", "ticks") >= Some(1)
    });

    assert_eq!(
        field(&mut engine, entity, "Homing", "home"),
        Some(ScriptValue::Vec3(at)),
        "`OnSpawn` ran where setup put the entity"
    );
    assert_eq!(
        field(&mut engine, entity, "Homing", "speed"),
        Some(ScriptValue::Float(2.0))
    );
}

/// **An edit after startup still reaches the world**: the bootstrap drained
/// the initial load, and the frame boundary registers what the hot reload
/// sends later — the behavior attached in setup takes its new field, keeping
/// the value setup named.
#[test]
fn a_behavior_attached_in_setup_takes_a_field_its_module_adds_after_startup() {
    let project = Scratch::with_scripts(
        "declared-in-setup",
        &[(
            "mover.erg",
            "behavior Mover {
             float speed = 1.5;
             int ticks = 0;
             void Update(float dt) { ticks += 1; }
         }",
        )],
    );
    let (mut engine, entity) = game_attaching(&project, "Mover", Vec3::ZERO);
    until(&mut engine, "`Mover` to run", |engine| {
        int(engine, entity, "Mover", "ticks") >= Some(1)
    });

    project.write_script(
        "mover.erg",
        "behavior Mover {
             float speed = 1.5;
             int ticks = 0;
             int extra = 7;
             void Update(float dt) { ticks += 1; }
         }",
    );

    until(&mut engine, "`Mover` to take its new field", |engine| {
        int(engine, entity, "Mover", "extra") == Some(7)
    });
    assert_eq!(
        field(&mut engine, entity, "Mover", "speed"),
        Some(ScriptValue::Float(2.0))
    );
}

/// A script component holding a mesh.
const HULL: &str = "component Hull { Mesh? model; }";

/// **A value made in code stays made in a script field**: attached through
/// `add_declared_component`, the named set names the mesh as made, never as a
/// project asset, and a save of the scene reports it not saved.
#[test]
fn a_made_value_in_a_script_field_stays_made() {
    use khora_sdk::khora_core::asset::{kinds, AssetUUID, NamedAsset, ReferenceForm};
    use khora_sdk::khora_core::script::ScriptAsset;
    use khora_sdk::khora_core::Runtime as Resources;
    use khora_sdk::khora_data::assets::NamedSet;
    use khora_sdk::khora_data::scene::record::ReportKind;
    use khora_sdk::khora_data::AssetStore;
    use khora_sdk::{SerializationGoal, SerializationService};

    let mut world = world_declaring("hull.erg", HULL);
    let entity = world.spawn(Transform::identity());
    let mesh = AssetUUID::new();
    let made = ScriptValue::Asset(ScriptAsset::new(NamedAsset {
        uuid: mesh,
        kind: kinds::MESH,
        form: ReferenceForm::Made,
    }));

    world
        .add_declared_component(entity, "Hull", &[("model", made)])
        .expect("`Hull` attaches");

    let named = NamedSet::scan(
        world.inner_world(),
        &Resources::default(),
        &AssetStore::new(),
    );
    assert!(named.names(mesh, kinds::MESH), "the mesh is named");
    assert!(
        named.names_made(mesh, kinds::MESH),
        "the mesh is named as made in code"
    );

    let inner = world.inner_world_mut();
    inner.mark_authored(entity).expect("authored");
    let id = inner.persistent_id(entity).expect("an identity");
    let (_, report) = SerializationService::new()
        .save_world_reporting(world.inner_world(), SerializationGoal::EditorInterchange)
        .unwrap_or_else(|e| panic!("the scene did not save: {e}"));
    assert!(
        report.iter().any(|entry| entry.kind == ReportKind::NotSaved
            && entry.component.as_deref() == Some("Hull")
            && entry.entity == Some(id)),
        "the save reports the mesh made in code not saved: {report:?}"
    );
}
