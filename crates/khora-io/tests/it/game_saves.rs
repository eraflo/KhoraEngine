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

//! Game saves through the serialization service: written against a level,
//! laid over it again, refused whole when they cannot be.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, SerializationGoal, SAVE_MAGIC_BYTES};
use khora_core::script::ScriptValue;
use khora_data::ecs::{ComponentKey, Name, Transform, World};
use khora_data::scene::{
    encoding_of, read_save_file, SaveFile, SaveRecord, SheetKey, SAVE_ENCODING_ID,
};
use khora_io::script::declarations::{apply_declarations, DeclaredComponents, ScriptDeclarations};
use khora_io::script::mirror::PreludeLoader;
use khora_io::serialization::{SerializationService, SerializationServiceError};
use khora_script::{compile_module, Diagnostic, MemoryLoader};

const GUARD_MODULE: &str = "ai/guard.erg";

/// Every goal a game can be saved for.
pub(super) const GOALS: [SerializationGoal; 6] = [
    SerializationGoal::EditorInterchange,
    SerializationGoal::SmallestFileSize,
    SerializationGoal::HumanReadableDebug,
    SerializationGoal::LongTermStability,
    SerializationGoal::PortableBinary,
    SerializationGoal::FastestLoad,
];

/// Returns what the game itself did in the save `file`, but in its zones.
pub(super) fn game_sheet(file: &SceneFile) -> SaveRecord {
    let parts = SaveFile::read(file).unwrap_or_else(|e| panic!("the save reads: {e:?}"));
    let own = parts.sheet(SheetKey::Game).expect("the game's own sheet");
    read_save_file(own).unwrap_or_else(|e| panic!("the game's sheet reads: {e:?}"))
}

/// Registers `Guard` and its state companion `Guard#state` in `world`, as
/// the engine does once the guard's module compiles.
fn declare_guard(world: &mut World) {
    let loader = PreludeLoader::new(
        MemoryLoader::new().with(GUARD_MODULE, "behavior Guard { int health = 100; }"),
    );
    let result = compile_module(&loader, GUARD_MODULE);
    let errors: Vec<&Diagnostic> = result.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "the guard should compile: {errors:?}");
    let program = result.program.expect("a program with no errors");
    let report = apply_declarations(
        world,
        &mut DeclaredComponents::default(),
        &[ScriptDeclarations {
            module: GUARD_MODULE.to_owned(),
            components: program.declared,
        }],
    );
    assert_eq!(
        report.registered,
        vec!["Guard".to_owned(), "Guard#state".to_owned()]
    );
}

/// The slot of `component`'s field `name`, with the component's key.
fn slot_of(world: &World, component: &str, name: &str) -> (ComponentKey, usize) {
    let key = world
        .components()
        .key_named(component)
        .unwrap_or_else(|| panic!("`{component}` is registered"));
    let slot = world
        .components()
        .vtable(key)
        .and_then(|vtable| vtable.columns.packed())
        .and_then(|packed| packed.slot_of(name))
        .unwrap_or_else(|| panic!("`{component}` has a field `{name}`"));
    (key, slot)
}

/// The value of `entity`'s `component` field `name`.
fn field_of(world: &World, entity: EntityId, component: &str, name: &str) -> Option<ScriptValue> {
    let (key, slot) = slot_of(world, component, name);
    world.row(entity, key)?.field(slot)
}

/// Adds `component` to `entity`, its named fields set, the others defaulted.
fn add(world: &mut World, entity: EntityId, component: &str, fields: &[(&str, ScriptValue)]) {
    let key = world
        .components()
        .key_named(component)
        .unwrap_or_else(|| panic!("`{component}` is registered"));
    let value = ScriptValue::Struct(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    );
    world
        .add_runtime_component(entity, key, &value)
        .unwrap_or_else(|e| panic!("`{component}` attaches: {e:?}"));
}

/// Writes `entity`'s `component` field `name` in place.
fn set(world: &mut World, entity: EntityId, component: &str, name: &str, value: ScriptValue) {
    let (key, slot) = slot_of(world, component, name);
    world
        .row_mut(entity, key)
        .unwrap_or_else(|| panic!("the entity holds `{component}`"))
        .set_field(slot, &value)
        .unwrap_or_else(|e| panic!("`{component}.{name}` takes {value:?}: {e:?}"));
}

/// A level, played: the world as played, the level's file and the name it is
/// known by, and the identities of the entities the test follows.
pub(super) struct Played {
    pub(super) world: World,
    pub(super) level_file: SceneFile,
    pub(super) level: AssetUUID,
    guard: PersistentId,
    bystander: PersistentId,
    doomed: PersistentId,
    spawned: PersistentId,
}

pub(super) fn played() -> Played {
    let service = SerializationService::new();
    let mut world = World::new();
    declare_guard(&mut world);
    let guard = world.spawn((
        Transform::from_translation(Vec3::new(1.0, 0.0, 0.0)),
        Name::new("Guard"),
    ));
    add(
        &mut world,
        guard,
        "Guard",
        &[("health", ScriptValue::Int(100))],
    );
    let bystander = world.spawn((Transform::identity(), Name::new("Bystander")));
    let doomed = world.spawn((Transform::identity(), Name::new("Doomed")));
    for entity in [guard, bystander, doomed] {
        world.mark_authored(entity).expect("authored");
    }
    let level_file = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let id = |world: &World, entity| world.persistent_id(entity).expect("an id");
    let (guard_id, bystander_id, doomed_id) =
        (id(&world, guard), id(&world, bystander), id(&world, doomed));

    // The run.
    world
        .get_mut::<Transform>(guard)
        .expect("placed")
        .translation = Vec3::new(1.0, 0.0, 7.0);
    set(&mut world, guard, "Guard", "health", ScriptValue::Int(40));
    add(
        &mut world,
        guard,
        "Guard#state",
        &[("state", ScriptValue::Str("Chase".into()))],
    );
    world.despawn(doomed);
    let spawned = world.spawn((
        Transform::from_translation(Vec3::new(3.0, 3.0, 3.0)),
        Name::new("Spawned"),
    ));
    let spawned_id = id(&world, spawned);

    Played {
        world,
        level_file,
        level: AssetUUID::new_v5("scenes/level.kscene"),
        guard: guard_id,
        bystander: bystander_id,
        doomed: doomed_id,
        spawned: spawned_id,
    }
}

fn twin(world: &World, id: PersistentId) -> EntityId {
    world
        .entity_with_id(id)
        .unwrap_or_else(|| panic!("nothing in the loaded world is {id:?}"))
}

/// **The round trip a player relies on.** A game saved in any goal's encoding
/// names its level, survives its own bytes, and loads back — over that level —
/// as the world that was saved: the moves, the behavior's changed field and
/// its state companion, the spawn, and the destruction.
#[test]
fn a_game_round_trips_through_save_game_and_load_game() {
    let service = SerializationService::new();
    let played = played();

    for goal in GOALS {
        let save = service
            .save_game(&played.world, played.level, &played.level_file, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not save: {e}"));
        assert_eq!(save.header.magic_bytes, SAVE_MAGIC_BYTES, "{goal:?}");
        let save = SceneFile::from_bytes(&save.to_bytes())
            .unwrap_or_else(|e| panic!("{goal:?}: the save file does not parse: {e:?}"));
        assert_eq!(
            service
                .saved_level(&save)
                .expect("the save names its level"),
            Some(played.level),
            "{goal:?}"
        );

        let mut loaded = World::new();
        let report = service
            .load_game(&mut loaded, &save, played.level, &played.level_file)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not load: {e}"));
        assert!(report.is_clean(), "{goal:?}: {report:?}");

        let guard = twin(&loaded, played.guard);
        assert_eq!(
            loaded.get::<Transform>(guard).map(|t| t.translation),
            Some(Vec3::new(1.0, 0.0, 7.0)),
            "{goal:?}: the move"
        );
        assert_eq!(
            field_of(&loaded, guard, "Guard", "health"),
            Some(ScriptValue::Int(40)),
            "{goal:?}: the field the game changed"
        );
        assert_eq!(
            field_of(&loaded, guard, "Guard#state", "state"),
            Some(ScriptValue::Str("Chase".into())),
            "{goal:?}: the state companion"
        );
        assert_eq!(
            loaded
                .get::<Name>(twin(&loaded, played.bystander))
                .map(Name::as_str),
            Some("Bystander"),
            "{goal:?}: the untouched entity, from the level"
        );
        assert!(
            loaded.entity_with_id(played.doomed).is_none(),
            "{goal:?}: the destroyed entity stays destroyed"
        );
        assert_eq!(
            loaded
                .get::<Name>(twin(&loaded, played.spawned))
                .map(Name::as_str),
            Some("Spawned"),
            "{goal:?}: the spawn"
        );
        assert_eq!(loaded.iter_entities().count(), 3, "{goal:?}");
    }
}

/// **`FastestLoad` has no save form of its own.** A snapshot refuses runtime
/// components by design, so a save asked for fastest load is written as a
/// compact record: the game's own sheet, in the file every save is.
#[test]
fn a_fastest_load_save_falls_back_to_compact() {
    let service = SerializationService::new();
    let played = played();

    let save = service
        .save_game(
            &played.world,
            played.level,
            &played.level_file,
            SerializationGoal::FastestLoad,
        )
        .expect("the game saves");

    assert_eq!(encoding_of(&save), SAVE_ENCODING_ID);
    let parts = SaveFile::read(&save).expect("the save reads");
    let own = parts.sheet(SheetKey::Game).expect("the game's own sheet");
    assert_eq!(encoding_of(own), "KH_COMPACT_V2");
}

/// **All of it or none of it.** A damaged save, a scene handed over as a
/// save, a save handed over as its own level: each is refused and the world it
/// was loaded into is left exactly as it was.
#[test]
fn load_game_is_atomic() {
    let service = SerializationService::new();
    let played = played();
    let save = service
        .save_game(
            &played.world,
            played.level,
            &played.level_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");

    let mut damaged = save.clone();
    let half = damaged.payload.len() / 2;
    damaged.payload.truncate(half);
    damaged.header.payload_length = half as u64;

    for (what, save_file, level_file) in [
        ("a damaged save", &damaged, &played.level_file),
        (
            "a scene as the save",
            &played.level_file,
            &played.level_file,
        ),
        ("a save as the level", &save, &save),
    ] {
        let mut world = World::new();
        let resident = world.spawn((Transform::identity(), Name::new("Resident")));
        let resident_id = world.mark_authored(resident).expect("authored");

        assert!(
            service
                .load_game(&mut world, save_file, played.level, level_file)
                .is_err(),
            "{what}: the load was not refused"
        );
        assert_eq!(world.iter_entities().count(), 1, "{what}");
        assert_eq!(world.persistent_id(resident), Some(resident_id), "{what}");
        assert_eq!(
            world.get::<Name>(resident).map(Name::as_str),
            Some("Resident"),
            "{what}"
        );
    }
}

/// A scene is not a save: asking it for the level it was taken against is an
/// error, not an answer.
#[test]
fn a_scene_was_taken_against_no_level() {
    let service = SerializationService::new();
    let played = played();

    let refusal = service
        .saved_level(&played.level_file)
        .expect_err("a scene is no game save");
    assert!(
        matches!(refusal, SerializationServiceError::ReadFailed(_)),
        "{refusal:?}"
    );
}

/// A save names its level whatever it is written in, even one that holds
/// nothing the game changed.
#[test]
fn a_save_names_its_level_in_every_encoding() {
    let service = SerializationService::new();
    let level = AssetUUID::new();
    let mut world = World::new();
    let hero = world.spawn((Transform::identity(), Name::new("Hero")));
    world.mark_authored(hero).expect("authored");
    let level_file = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");

    for goal in GOALS {
        let save = service
            .save_game(&world, level, &level_file, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not save: {e}"));
        let save = SceneFile::from_bytes(&save.to_bytes())
            .unwrap_or_else(|e| panic!("{goal:?}: the save file does not parse: {e:?}"));
        let named = service
            .saved_level(&save)
            .unwrap_or_else(|e| panic!("{goal:?}: the save names no level: {e}"));
        assert_eq!(named, Some(level), "{goal:?}");
    }
}

/// A save laid over another level than its own is refused, naming both, and
/// the world it was to replace is left exactly as it was — even when the other
/// level holds the very same scene.
#[test]
fn a_save_of_another_level_is_refused() {
    let service = SerializationService::new();
    let played = played();
    let other = AssetUUID::new_v5("scenes/other.kscene");

    for goal in GOALS {
        let save = service
            .save_game(&played.world, played.level, &played.level_file, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not save: {e}"));
        let mut world = World::new();
        let gone = world.spawn((Transform::identity(), Name::new("Gone")));
        let resident = world.spawn((
            Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            Name::new("Resident"),
        ));
        let resident_id = world.mark_authored(resident).expect("authored");
        assert!(world.despawn(gone));

        let refusal = service
            .load_game(&mut world, &save, other, &played.level_file)
            .expect_err("a save of another level is refused");

        let SerializationServiceError::OtherLevel { saved, loaded } = &refusal else {
            panic!("{goal:?}: refused for another reason: {refusal:?}");
        };
        let expected = (Some(played.level), Some(other));
        assert_eq!((*saved, *loaded), expected, "{goal:?}");
        let message = refusal.to_string();
        for level in [played.level, other] {
            assert!(
                message.contains(&level.to_string()),
                "{goal:?}: the refusal does not name {level}: {message}"
            );
        }
        assert_eq!(world.iter_entities().collect::<Vec<_>>(), [resident]);
        assert_eq!(world.persistent_id(resident), Some(resident_id));
        assert_eq!(
            world.get::<Name>(resident).map(Name::as_str),
            Some("Resident")
        );
        assert_eq!(
            world.get::<Transform>(resident).map(|t| t.translation),
            Some(Vec3::new(1.0, 2.0, 3.0))
        );
        assert_eq!(
            world.spawn(Transform::identity()).index,
            gone.index,
            "{goal:?}: the refused load kept a freed entity id"
        );
    }
}

/// **What reading the save adapts is in the load's report.** A hand edit
/// wrote text into the save's `Guard.health`, an `int`: laying the save drops
/// it, and `load_game` says so — the guard, `Guard`, `health` — as it would for
/// any other adaptation of the load. The level's own health comes back.
#[test]
fn load_game_reports_a_value_the_save_could_not_hold() {
    use khora_data::scene::record::{Record, ReportKind, VariantPayload};
    use khora_data::scene::{write_save_file, CompactEncoding};

    let service = SerializationService::new();
    let played = played();
    let save_file = service
        .save_game(
            &played.world,
            played.level,
            &played.level_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");

    // The hand edit: a well-formed value, of another type than the field declares.
    let mut save = game_sheet(&save_file);
    let health = save
        .sheet
        .traits
        .iter_mut()
        .find(|column| column.component == "Guard" && column.path.to_string() == "health")
        .expect("the save holds the health the game changed");
    assert_eq!(health.rows, [played.guard]);
    let [Record::Variant {
        variant, payload, ..
    }] = health.values.as_mut_slice()
    else {
        panic!("a declared field is written with its kind: {health:?}");
    };
    *variant = "Str".to_owned();
    *payload = VariantPayload::Newtype(Box::new(Record::Str("Chase".to_owned())));
    let sheet = write_save_file(&save, &CompactEncoding).expect("the edited sheet writes");
    let mut parts = SaveFile::read(&save_file).expect("the save reads");
    parts.set_sheet(SheetKey::Game, sheet);
    let save_file = parts.to_file();

    let mut loaded = World::new();
    let report = service
        .load_game(&mut loaded, &save_file, played.level, &played.level_file)
        .unwrap_or_else(|e| panic!("the edited save does not load: {e}"));
    let dropped: Vec<_> = report
        .entries
        .iter()
        .filter(|entry| {
            entry.entity == Some(played.guard)
                && entry.component.as_deref() == Some("Guard")
                && entry.path == "health"
                && entry.kind == ReportKind::Dropped
        })
        .collect();
    assert_eq!(
        dropped.len(),
        1,
        "the dropped `Guard.health` is reported exactly once: {report:?}"
    );
    assert_eq!(
        field_of(&loaded, twin(&loaded, played.guard), "Guard", "health"),
        Some(ScriptValue::Int(100)),
        "the guard takes the level's health back"
    );
}

/// The camera of a scene, played: the world as played, the base scene's
/// file, and the camera's identity. The scene's camera is `scene`; the run
/// leaves it `played`.
fn played_camera(
    scene: khora_data::ecs::Camera,
    played: khora_data::ecs::Camera,
) -> (World, SceneFile, PersistentId) {
    let service = SerializationService::new();
    let mut world = World::new();
    let eye = world.spawn((Transform::identity(), Name::new("Eye"), scene));
    world.mark_authored(eye).expect("authored");
    let base_file = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let id = world.persistent_id(eye).expect("an id");
    *world
        .get_mut::<khora_data::ecs::Camera>(eye)
        .expect("a camera") = played;
    (world, base_file, id)
}

/// The `Unusable` entries of `report`.
fn unusable(report: &khora_data::scene::record::LoadReport) -> Vec<String> {
    report
        .entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                khora_data::scene::record::ReportKind::Unusable { .. }
            )
        })
        .map(ToString::to_string)
        .collect()
}

/// A game that left its camera's near plane at 0 loads with the 0 kept, and
/// the report says so once — not once per record the merge read it from.
#[test]
fn load_game_reports_an_unusable_camera_once() {
    use khora_data::ecs::Camera;
    let service = SerializationService::new();
    let broken = Camera::new_perspective(1.0, 0.0, 100.0);
    let (world, base_file, eye) = played_camera(Camera::default_perspective(), broken);
    let save = service
        .save_game(
            &world,
            AssetUUID::new_v5("scenes/eye.kscene"),
            &base_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");

    let mut loaded = World::new();
    let report = service
        .load_game(
            &mut loaded,
            &save,
            AssetUUID::new_v5("scenes/eye.kscene"),
            &base_file,
        )
        .expect("the game loads");

    assert_eq!(loaded.get::<Camera>(twin(&loaded, eye)), Some(&broken));
    assert_eq!(unusable(&report).len(), 1, "{:#?}", unusable(&report));
}

/// A scene whose camera's near plane is 0, played by a game that moved it
/// to 0.1: the game loads with a usable camera, and the report holds
/// nothing unusable — what the scene held before the game is not loaded.
#[test]
fn load_game_reports_nothing_unusable_of_a_camera_the_game_fixed() {
    use khora_data::ecs::Camera;
    let service = SerializationService::new();
    let fixed = Camera::new_perspective(1.0, 0.1, 100.0);
    let (world, base_file, eye) = played_camera(Camera::new_perspective(1.0, 0.0, 100.0), fixed);
    let save = service
        .save_game(
            &world,
            AssetUUID::new_v5("scenes/eye.kscene"),
            &base_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");

    let mut loaded = World::new();
    let report = service
        .load_game(
            &mut loaded,
            &save,
            AssetUUID::new_v5("scenes/eye.kscene"),
            &base_file,
        )
        .expect("the game loads");

    assert_eq!(loaded.get::<Camera>(twin(&loaded, eye)), Some(&fixed));
    assert!(unusable(&report).is_empty(), "{:#?}", unusable(&report));
}

/// Returns a world in a level of two entities, that level's file and what it is called.
fn in_a_level() -> (World, SceneFile, AssetUUID) {
    let service = SerializationService::new();
    let mut author = World::new();
    for name in ["Door", "Lamp"] {
        author.spawn((Transform::identity(), Name::new(name)));
    }
    let goal = SerializationGoal::EditorInterchange;
    let level = service.save_world(&author, goal).expect("the level saves");
    let mut world = World::new();
    let opened = service.load_world(&level, &mut world);
    opened.expect("the level opens");
    (world, level, AssetUUID::new_v5("levels/room.kscene"))
}

/// **A saved entity is known in its world by the identity the save gave it**: whoever asks for
/// it after the save finds that very entity in the game loaded, not another.
#[test]
fn an_entity_saved_is_known_by_the_identity_in_the_save() {
    let (mut world, base, level) = in_a_level();
    let names = ["First", "Second", "Third"];
    let made = names.map(|name| world.spawn((Transform::identity(), Name::new(name))));
    let service = SerializationService::new();
    let goal = SerializationGoal::SmallestFileSize;
    let save = service.save_game(&world, level, &base, goal);
    let save = save.expect("the game saves");
    let mut again = World::new();
    let loaded = service.load_game(&mut again, &save, level, &base);
    assert!(loaded.expect("the game loads").is_clean());

    // Asked in another order than the save met them in.
    for (one, name) in made.into_iter().zip(names).rev() {
        let known = world.persistent_id(one).expect("alive");
        let found = again.entity_with_id(known);
        let found = found.and_then(|found| again.get::<Name>(found));
        assert_eq!(found.map(Name::as_str), Some(name));
    }
}

/// **A world saved without its zones is loaded in none**: what is made after the load is of the
/// game itself, not of a zone nobody opened.
#[test]
fn a_game_loaded_without_zones_has_no_active_one() {
    let (mut world, base, level) = in_a_level();
    world.set_active_zone(Some(ZoneId::named("cellar")));
    world.spawn((Transform::identity(), Name::new("Barrel")));
    let service = SerializationService::new();
    let goal = SerializationGoal::SmallestFileSize;
    let save = service.save_game(&world, level, &base, goal);
    let save = save.expect("the game saves");

    let mut again = World::new();
    let loaded = service.load_game(&mut again, &save, level, &base);

    assert!(loaded.expect("the game loads").is_clean());
    assert_eq!(again.entity_count(), 3);
    assert_eq!(again.active_zone(), None);
    let made = again.spawn(Transform::identity());
    assert_eq!(again.zone_of(made), None);
}
