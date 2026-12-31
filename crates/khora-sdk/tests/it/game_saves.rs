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

//! A game saved and loaded through the `GameWorld` façade alone.

use std::sync::Arc;

use khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::scene::record::ReportKind;
use khora_sdk::khora_data::scene::{read_save_file, SaveFile, SaveRecord, SheetKey, StampSource};
use khora_sdk::prelude::ecs::{Name, Transform};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    GameLevel, GameWorld, LoadOutcome, SceneFile, SerializationGoal, SerializationService,
    SerializationServiceError,
};

/// A level as it ships — two authored entities — its scene file, and the
/// identity the game knows it by.
fn level() -> (GameWorld, SceneFile, AssetUUID) {
    let mut world = GameWorld::new();
    for (name, x) in [("Hero", 0.0), ("Door", 5.0)] {
        let entity = world.spawn((
            Transform::from_translation(Vec3::new(x, 0.0, 0.0)),
            Name::new(name),
        ));
        world
            .inner_world_mut()
            .mark_authored(entity)
            .expect("a level's entities are authored");
    }
    let scene = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves");
    (world, scene, AssetUUID::new_v5("levels/one.kscene"))
}

/// Returns the level `id` that `file` holds, as the game's own.
pub(super) fn game_level(id: AssetUUID, file: &SceneFile) -> Option<GameLevel> {
    let file = Arc::new(file.clone());
    Some(GameLevel { id, file })
}

/// Returns what the game itself did in the save `file`, but in its zones.
pub(super) fn game_sheet(file: &SceneFile) -> SaveRecord {
    let parts = SaveFile::read(file).unwrap_or_else(|e| panic!("the save reads: {e:?}"));
    let own = parts.sheet(SheetKey::Game).expect("the game's own sheet");
    read_save_file(own).unwrap_or_else(|e| panic!("the game's sheet reads: {e:?}"))
}

fn named(world: &GameWorld, name: &str) -> Option<Transform> {
    world
        .iter_entities()
        .find(|entity| {
            world
                .get_component::<Name>(*entity)
                .is_some_and(|n| n.as_str() == name)
        })
        .and_then(|entity| world.get_transform(entity).copied())
}

/// **The façade a game saves through.** What the run changed and spawned
/// comes back in a fresh `GameWorld`; what it left alone comes from the
/// level.
#[test]
fn a_game_world_saves_and_loads_a_game() {
    let (mut world, scene, scene_id) = level();
    let hero = world
        .iter_entities()
        .find(|entity| {
            world
                .get_component::<Name>(*entity)
                .is_some_and(|n| n.as_str() == "Hero")
        })
        .expect("the hero");
    world.update_transform(hero, |t| t.translation = Vec3::new(2.0, 0.0, 1.0));
    world.spawn((
        Transform::from_translation(Vec3::new(9.0, 0.0, 0.0)),
        Name::new("Loot"),
    ));

    let save = world
        .save_game(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    let save = SceneFile::from_bytes(&save.to_bytes()).expect("the save parses");

    let mut loaded = GameWorld::new();
    loaded
        .load_game(&save, scene_id, &scene)
        .expect("the game loads");

    assert_eq!(loaded.iter_entities().count(), 3);
    assert_eq!(
        named(&loaded, "Hero").map(|t| t.translation),
        Some(Vec3::new(2.0, 0.0, 1.0))
    );
    assert_eq!(
        named(&loaded, "Door").map(|t| t.translation),
        Some(Vec3::new(5.0, 0.0, 0.0))
    );
    assert_eq!(
        named(&loaded, "Loot").map(|t| t.translation),
        Some(Vec3::new(9.0, 0.0, 0.0))
    );
}

/// A save that cannot be loaded leaves the `GameWorld` exactly as it was.
#[test]
fn a_game_world_refuses_a_damaged_save_whole() {
    let (mut world, scene, scene_id) = level();
    let mut save = world
        .save_game(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    save.payload.truncate(save.payload.len() / 2);
    save.header.payload_length = save.payload.len() as u64;

    let (mut target, _, _) = level();
    let before = target.iter_entities().count();
    assert!(target.load_game(&save, scene_id, &scene).is_err());
    assert_eq!(target.iter_entities().count(), before);
    assert_eq!(
        named(&target, "Hero").map(|t| t.translation),
        Some(Vec3::ZERO)
    );
}

/// The two ways a `GameWorld` loads a game, by name.
type Load = fn(&mut GameWorld, &SceneFile, AssetUUID, &SceneFile) -> LoadOutcome;

/// Loads a game at once, and filed on a world no engine runs.
const LOADS: [(&str, Load); 2] = [
    ("load_game", |world, save, level, scene| {
        world.load_game(save, level, scene)
    }),
    ("file_load_game", |world, save, level, scene| {
        let ticket = world.file_load_game(save, game_level(level, scene));
        world
            .take_load_outcome(ticket)
            .expect("a world no engine runs loads at once")
    }),
];

/// A save laid over another level than its own is refused, naming both, and
/// leaves the `GameWorld` as it was, whichever way it is loaded.
#[test]
fn a_game_world_refuses_a_save_of_another_level() {
    let (mut world, scene, scene_id) = level();
    let save = world
        .save_game(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    let other = AssetUUID::new_v5("levels/two.kscene");

    for (way, load) in LOADS {
        let mut target = GameWorld::new();
        let resident = target.spawn((
            Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            Name::new("Resident"),
        ));

        let refusal = load(&mut target, &save, other, &scene)
            .expect_err("a save of another level is refused");

        assert!(
            matches!(
                refusal,
                SerializationServiceError::OtherLevel { saved, loaded }
                    if (saved, loaded) == (Some(scene_id), Some(other))
            ),
            "{way}: {refusal:?}"
        );
        assert_eq!(target.iter_entities().collect::<Vec<_>>(), [resident]);
        assert_eq!(
            named(&target, "Resident").map(|t| t.translation),
            Some(Vec3::new(1.0, 2.0, 3.0)),
            "{way}"
        );
    }
}

/// A level edited since the save: what play changed is kept, and the rest
/// follows the level, whichever way the game is loaded. The one place both
/// changed is reported.
#[test]
fn a_game_keeps_what_play_changed_and_follows_the_level_for_the_rest() {
    let (mut world, scene, scene_id) = level();
    let hero = entity_named(&world, "Hero");
    let played_at = Vec3::new(2.0, 0.0, 1.0);
    world.update_transform(hero, |t| t.translation = played_at);
    world.spawn((
        Transform::from_translation(Vec3::new(9.0, 0.0, 0.0)),
        Name::new("Loot"),
    ));
    let save = world
        .save_game(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    let hero_id = world.inner_world().persistent_id(hero);

    // The author moves and grows the hero, moves the door and adds a chest.
    let service = SerializationService::new();
    let mut authoring = GameWorld::new();
    service
        .load_world(&scene, authoring.inner_world_mut())
        .expect("the level opens");
    let (hero, door) = (
        entity_named(&authoring, "Hero"),
        entity_named(&authoring, "Door"),
    );
    let grown = Vec3::new(2.0, 2.0, 2.0);
    authoring.update_transform(hero, |t| {
        t.translation = Vec3::new(-7.0, 0.0, 0.0);
        t.scale = grown;
    });
    authoring.update_transform(door, |t| t.translation.x = 6.0);
    let chest = authoring.spawn((
        Transform::from_translation(Vec3::new(0.0, 0.0, 8.0)),
        Name::new("Chest"),
    ));
    authoring
        .inner_world_mut()
        .mark_authored(chest)
        .expect("authored");
    let edited = service
        .save_world(
            authoring.inner_world(),
            SerializationGoal::EditorInterchange,
        )
        .expect("the edited level saves");

    for (way, load) in LOADS {
        let mut loaded = GameWorld::new();
        let report = load(&mut loaded, &save, scene_id, &edited)
            .unwrap_or_else(|e| panic!("{way}: the game does not load: {e}"));

        let hero = named(&loaded, "Hero").expect("the hero");
        assert_eq!(hero.translation, played_at, "{way}: what play changed");
        assert_eq!(
            hero.scale, grown,
            "{way}: what the author changed beside it"
        );
        for (name, at) in [
            ("Door", Vec3::new(6.0, 0.0, 0.0)),
            ("Chest", Vec3::new(0.0, 0.0, 8.0)),
            ("Loot", Vec3::new(9.0, 0.0, 0.0)),
        ] {
            let found = named(&loaded, name).map(|t| t.translation);
            assert_eq!(found, Some(at), "{way}: {name}");
        }
        assert_eq!(loaded.iter_entities().count(), 4, "{way}");
        let [entry] = report.entries.as_slice() else {
            panic!("{way}: the hero's position alone was changed by both: {report:?}");
        };
        assert_eq!(entry.kind, ReportKind::BothChanged, "{way}");
        assert_eq!(entry.entity, hero_id, "{way}");
        assert_eq!(
            (entry.component.as_deref(), entry.path.as_str()),
            (Some("Transform"), "translation"),
            "{way}"
        );
    }
}

/// A mesh made in code laid by play over the level's leaves no trace in the
/// save, which reports it: loaded, the entity has the level's mesh back.
#[test]
fn a_mesh_made_in_code_gives_the_level_its_own_back() {
    let (mut world, _, scene_id) = level();
    let hero = entity_named(&world, "Hero");
    let authored = AssetRef::<Mesh>::Asset(AssetUUID::new_v5("meshes/hero.gltf"));
    world.add_component(hero, authored.clone());
    let scene = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves");
    *world
        .get_component_mut::<AssetRef<Mesh>>(hero)
        .expect("the hero has a mesh") = AssetRef::Made(AssetUUID::new());

    let (save, left_out) = world
        .save_game_reporting(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");

    let [entry] = left_out.as_slice() else {
        panic!("the mesh alone is not saved: {left_out:?}");
    };
    assert_eq!(entry.kind, ReportKind::NotSaved);
    assert_eq!(entry.entity, world.inner_world().persistent_id(hero));
    assert_eq!(entry.component.as_deref(), Some("AssetRef<Mesh>"));
    let sheet = game_sheet(&save).sheet;
    assert!(sheet.is_empty(), "the save holds a difference: {sheet:?}");

    let mut loaded = GameWorld::new();
    let report = loaded
        .load_game(&save, scene_id, &scene)
        .expect("the game loads");
    assert!(report.is_clean(), "{report:?}");
    let hero = entity_named(&loaded, "Hero");
    assert_eq!(
        loaded.get_component::<AssetRef<Mesh>>(hero),
        Some(&authored)
    );
}

/// The stamps a level links to, held in memory by asset id — what the
/// shipped game's asset service is to `run_default`.
struct Stamps(std::collections::HashMap<AssetUUID, khora_sdk::khora_data::scene::SceneRecord>);

impl StampSource for Stamps {
    fn stamp(&self, id: AssetUUID) -> Result<khora_sdk::khora_data::scene::SceneRecord, String> {
        self.0
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("no stamp {id:?}"))
    }
}

/// A level holding an imprint — saved with its stamps, as the editor
/// writes it, and loaded the way `run_default` loads it — saves and loads a
/// game through the `GameWorld` façade like any other level.
#[test]
fn a_game_world_saves_a_game_over_a_level_holding_an_imprint() {
    use khora_sdk::khora_data::scene::{capture_subtree, lay_stamp, read_scene_file};

    let mut crate_world = GameWorld::new();
    let lid = crate_world.spawn((Transform::identity(), Name::new("Crate")));
    crate_world
        .inner_world_mut()
        .mark_authored(lid)
        .expect("a stamp's entities are authored");
    let stamp_id = AssetUUID::new_v5("stamps/crate.kstamp");
    let record = capture_subtree(crate_world.inner_world(), lid).expect("the crate captures");
    let stamps = std::sync::Arc::new(Stamps([(stamp_id, record)].into_iter().collect()));

    let mut authoring = GameWorld::new();
    lay_stamp(authoring.inner_world_mut(), stamp_id, stamps.as_ref())
        .expect("the crate instantiates");
    let service = SerializationService::with_stamps(stamps.clone());
    let scene = service
        .save_world(
            authoring.inner_world(),
            SerializationGoal::EditorInterchange,
        )
        .expect("the level saves");
    assert_eq!(
        read_scene_file(&scene).expect("reads").imprints.len(),
        1,
        "the level links to its stamp"
    );
    let scene_id = AssetUUID::new_v5("levels/crates.kscene");

    let mut world = GameWorld::new();
    let id = AssetUUID::new();
    assert!(world.stamps().stamp(id).is_err(), "none before one is set");
    world.set_stamps(stamps.clone());
    let set: std::sync::Arc<dyn StampSource + Send + Sync> = stamps.clone();
    assert!(std::sync::Arc::ptr_eq(&world.stamps(), &set));
    service
        .load_world(&scene, world.inner_world_mut())
        .expect("the level loads, as run_default loads it");
    let crate_entity = world.iter_entities().next().expect("the crate");
    world.update_transform(crate_entity, |t| t.translation = Vec3::new(4.0, 0.0, 0.0));

    let save = world
        .save_game(scene_id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    let mut loaded = GameWorld::new();
    loaded.set_stamps(stamps.clone());
    loaded
        .load_game(&save, scene_id, &scene)
        .expect("the game loads");
    assert_eq!(
        named(&loaded, "Crate").map(|t| t.translation),
        Some(Vec3::new(4.0, 0.0, 0.0))
    );
}

/// The entity of `world` named `name`.
fn entity_named(world: &GameWorld, name: &str) -> khora_sdk::prelude::ecs::EntityId {
    world
        .iter_entities()
        .find(|entity| {
            world
                .get_component::<Name>(*entity)
                .is_some_and(|n| n.as_str() == name)
        })
        .unwrap_or_else(|| panic!("no entity named {name}"))
}

/// **A game save says what it left out.** A mesh made in code given to an
/// entity during play is not written, and the save reports it `NotSaved` on
/// that entity.
#[test]
fn save_game_reporting_reports_a_mesh_made_in_code_left_out() {
    let (mut world, scene, id) = level();
    let hero = entity_named(&world, "Hero");
    world.add_component(hero, AssetRef::<Mesh>::Made(AssetUUID::new()));

    let (_, left_out) = world
        .save_game_reporting(id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");

    let hero_id = world.inner_world().persistent_id(hero);
    assert!(
        left_out
            .iter()
            .any(|entry| entry.kind == ReportKind::NotSaved
                && entry.entity == hero_id
                && entry.component.as_deref() == Some("AssetRef<Mesh>")),
        "the game save does not report the mesh made in code: {left_out:?}"
    );
}

/// **A game save holding a mesh made in code is refused it.** Such a value
/// names a mesh only its session had; a save edited to hold one loads without
/// it, the load reporting it `Dropped`, and the entity keeps the rest.
#[test]
fn a_mesh_made_in_code_written_into_a_game_save_is_dropped_and_reported() {
    use khora_sdk::khora_data::scene::record::Record;
    use khora_sdk::khora_data::scene::{write_save_file, CompactEncoding};

    let (mut world, scene, id) = level();
    let hero = entity_named(&world, "Hero");
    world.add_component(hero, AssetRef::<Mesh>::Asset(AssetUUID::new()));
    let saved = world
        .save_game(id, &scene, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    let mut save = game_sheet(&saved);
    let mut forged = 0;
    // The level's hero has no mesh: the save adds it, whole.
    for page in &mut save.sheet.added.pages {
        let Some(column) = page
            .components
            .iter()
            .position(|name| name == "AssetRef<Mesh>")
        else {
            continue;
        };
        for value in &mut page.columns[column] {
            if let Record::Variant { variant, .. } = &mut **value {
                *variant = "Made".to_owned();
                forged += 1;
            }
        }
    }
    assert_eq!(forged, 1, "the save holds the hero's mesh");
    let sheet = write_save_file(&save, &CompactEncoding).expect("the sheet is written");
    let mut parts = SaveFile::read(&saved).expect("the save reads back");
    parts.set_sheet(SheetKey::Game, sheet);
    let forged = parts.to_file();

    let report = world
        .load_game(&forged, id, &scene)
        .expect("the save loads");

    let hero = entity_named(&world, "Hero");
    assert_eq!(
        world.get_component::<AssetRef<Mesh>>(hero),
        None,
        "the load kept a mesh made in code read from a save"
    );
    assert!(
        report
            .entries
            .iter()
            .any(|entry| entry.kind == ReportKind::Dropped
                && entry.component.as_deref() == Some("AssetRef<Mesh>")),
        "the load does not report the mesh it refused: {:?}",
        report.entries
    );
}
