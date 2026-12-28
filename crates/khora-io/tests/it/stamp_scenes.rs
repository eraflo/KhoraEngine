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

//! Scenes holding imprints through the serialization service: saved
//! as links when the service can read stamps, expanded when it cannot, and
//! loaded from the stamps as they are now — game saves included.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_data::ecs::{Imprint, Name, Parent, Transform, World};
use khora_data::scene::{
    apply, capture_subtree, lay_stamp, read_save_file, read_scene_file, write_scene_file,
    CompactEncoding, Identity, SceneRecord, StampSource,
};
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_io::serialization::{AssetStamps, SerializationService};
use khora_telemetry::MetricsRegistry;

/// Stamps held in memory, by asset id.
#[derive(Debug, Clone, Default)]
pub(super) struct Library(HashMap<AssetUUID, SceneRecord>);

impl Library {
    pub(super) fn with(mut self, id: AssetUUID, record: SceneRecord) -> Self {
        self.0.insert(id, record);
        self
    }

    pub(super) fn service(&self) -> SerializationService {
        SerializationService::with_stamps(Arc::new(self.clone()))
    }
}

impl StampSource for Library {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.0
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("no stamp {id:?} in the library"))
    }
}

/// A turret stamp — a root and its barrel and sight — by its ids.
pub(super) struct Turret {
    pub(super) record: SceneRecord,
    pub(super) root: PersistentId,
    pub(super) barrel: PersistentId,
    pub(super) sight: PersistentId,
}

pub(super) fn turret() -> Turret {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new("Turret")));
    let barrel = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        Name::new("Barrel"),
    ));
    let sight = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 0.0, 1.0)),
        Name::new("Sight"),
    ));
    world.set_parent(barrel, Some(root));
    world.set_parent(sight, Some(root));
    for entity in [root, barrel, sight] {
        world.mark_authored(entity).expect("authored");
    }
    Turret {
        record: capture_subtree(&world, root).expect("the turret captures"),
        root: id(&world, root),
        barrel: id(&world, barrel),
        sight: id(&world, sight),
    }
}

/// The turret with its sight renamed — an edit of the stamp.
pub(super) fn renamed_sight(turret: &Turret) -> SceneRecord {
    let mut world = World::new();
    apply(&mut world, &turret.record, Identity::Keep).expect("the stamp opens");
    let sight = entity(&world, turret.sight);
    world.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    capture_subtree(&world, entity(&world, turret.root)).expect("captures")
}

/// A level holding a turret imprint, its barrel pushed sideways.
struct Level {
    world: World,
    imprint: PersistentId,
}

fn level(stamp: AssetUUID, turret: &Turret, library: &Library) -> Level {
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    world.mark_authored(level).expect("authored");
    let root = lay_stamp(&mut world, stamp, library).expect("the turret instantiates");
    world.set_parent(root, Some(level));
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 3.0;
    Level { world, imprint }
}

pub(super) fn id(world: &World, entity: EntityId) -> PersistentId {
    world
        .persistent_id(entity)
        .expect("a live entity has an id")
}

pub(super) fn entity(world: &World, id: PersistentId) -> EntityId {
    world
        .entity_with_id(id)
        .unwrap_or_else(|| panic!("nothing in the world is {id:?}"))
}

/// One entity as a test sees it: identity, name, translation, parent's
/// identity, the stamp it is an imprint of.
pub(super) type Observed = (
    PersistentId,
    Option<String>,
    Option<Vec3>,
    Option<PersistentId>,
    Option<AssetUUID>,
);

/// What a test can observe of a world, sorted by identity.
pub(super) fn observed(world: &World) -> Vec<Observed> {
    let mut seen: Vec<_> = world
        .iter_entities()
        .map(|e| {
            (
                id(world, e),
                world.get::<Name>(e).map(|n| n.as_str().to_owned()),
                world.get::<Transform>(e).map(|t| t.translation),
                world
                    .get::<Parent>(e)
                    .and_then(|p| world.persistent_id(p.0)),
                world.get::<Imprint>(e).map(|link| link.stamp),
            )
        })
        .collect();
    seen.sort_by_key(|(id, ..)| *id);
    seen
}

/// A world holding one entity, to check a refused load leaves it as it was.
pub(super) fn bystander_world() -> World {
    let mut world = World::new();
    let bystander = world.spawn((Transform::identity(), Name::new("Bystander")));
    world.mark_authored(bystander).expect("authored");
    world
}

const RECORD_GOALS: [SerializationGoal; 3] = [
    SerializationGoal::EditorInterchange,
    SerializationGoal::HumanReadableDebug,
    SerializationGoal::PortableBinary,
];

/// A service that reads stamps saves an imprint as a link — the file
/// holds the link and no member — and loads it back, from its own bytes, as
/// the world that was saved: every member under its derived id, the
/// override, the link on the root.
#[test]
fn a_scene_with_an_imprint_round_trips_through_files() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let level = level(stamp, &turret, &library);
    let service = library.service();

    for goal in RECORD_GOALS {
        let file = service
            .save_world(&level.world, goal)
            .expect("the scene saves");
        let file = SceneFile::from_bytes(&file.to_bytes()).expect("its bytes read back");
        let record = read_scene_file(&file).expect("the file reads");
        assert_eq!(record.imprints.len(), 1, "{goal:?}: the imprint is a link");
        assert!(
            !record.pages.iter().any(|page| page
                .rows
                .contains(&PersistentId::within(level.imprint, turret.barrel))),
            "{goal:?}: the file holds a member's row"
        );

        let mut dst = World::new();
        service
            .replace_world(&file, &mut dst)
            .unwrap_or_else(|e| panic!("{goal:?}: the scene does not load: {e}"));
        assert_eq!(observed(&dst), observed(&level.world), "{goal:?}");
    }
}

/// A scene saved with an imprint takes an edit of its stamp made since:
/// the same file, loaded by a service reading the edited stamp, shows it —
/// and keeps the scene's override.
#[test]
fn a_stamp_edit_reaches_a_saved_scene() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let level = level(stamp, &turret, &library);
    let file = library
        .service()
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");

    let edited = Library::default().with(stamp, renamed_sight(&turret));
    let mut dst = World::new();
    edited
        .service()
        .replace_world(&file, &mut dst)
        .expect("the scene loads");

    let sight = entity(&dst, PersistentId::within(level.imprint, turret.sight));
    assert_eq!(dst.get::<Name>(sight).map(Name::as_str), Some("Sight Mk2"));
    let barrel = entity(&dst, PersistentId::within(level.imprint, turret.barrel));
    assert_eq!(
        dst.get::<Transform>(barrel).map(|t| t.translation),
        Some(Vec3::new(3.0, 1.0, 0.0))
    );
}

/// A service with no stamp source cannot collapse an imprint: it saves it
/// expanded — every member a row, the link a component of the root — and
/// that file loads anywhere. A service that reads stamps, saving the world
/// it loaded, collapses the imprint again.
#[test]
fn without_stamps_an_imprint_is_saved_expanded_and_collapses_later() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let level = level(stamp, &turret, &library);

    let plain = SerializationService::new();
    let file = plain
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let record = read_scene_file(&file).expect("the file reads");
    assert!(record.imprints.is_empty(), "nothing to collapse with");
    for member in [turret.barrel, turret.sight] {
        let member = PersistentId::within(level.imprint, member);
        assert!(
            record.pages.iter().any(|page| page.rows.contains(&member)),
            "the expanded scene holds {member:?}"
        );
    }

    let mut dst = World::new();
    plain
        .replace_world(&file, &mut dst)
        .expect("an expanded scene loads anywhere");
    assert_eq!(observed(&dst), observed(&level.world));

    let file = library
        .service()
        .save_world(&dst, SerializationGoal::EditorInterchange)
        .expect("the scene saves again");
    let record = read_scene_file(&file).expect("the file reads");
    assert_eq!(record.imprints.len(), 1, "collapsed again");
    assert_eq!(record.imprints[0].root, level.imprint);
}

/// A scene that links to stamps cannot be loaded by a service that reads
/// none — nor by one whose stamps lack the one it names: the load is
/// refused whole and the world is left exactly as it was.
#[test]
fn a_linked_scene_is_refused_without_its_stamp() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let level = level(stamp, &turret, &library);
    let file = library
        .service()
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");

    for (case, service) in [
        ("no stamp source", SerializationService::new()),
        ("a source without it", Library::default().service()),
    ] {
        let mut world = bystander_world();
        let before = observed(&world);
        assert!(
            service.replace_world(&file, &mut world).is_err(),
            "{case}: replace"
        );
        assert_eq!(
            observed(&world),
            before,
            "{case}: replace changed the world"
        );
        assert!(
            service.load_world(&file, &mut world).is_err(),
            "{case}: load"
        );
        assert_eq!(observed(&world), before, "{case}: load changed the world");
    }
}

/// The fastest load — Play's snapshot — keeps the world expanded, as it
/// is: it loads without any stamp, members and link included.
#[test]
fn a_snapshot_keeps_imprints_expanded() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let level = level(stamp, &turret, &library);

    let file = library
        .service()
        .save_world(&level.world, SerializationGoal::FastestLoad)
        .expect("the snapshot saves");
    let mut dst = World::new();
    SerializationService::new()
        .replace_world(&file, &mut dst)
        .expect("a snapshot needs no stamp");
    assert_eq!(observed(&dst), observed(&level.world));
}

/// A game played on a scene holding an imprint saves what play changed —
/// against the scene as expanded, so the imprint's untouched members are
/// not taken for entities the game made — and loads back with the scene:
/// what play moved stays moved, and an edit of the stamp made since reaches
/// what play left alone.
#[test]
fn a_game_save_over_a_scene_with_imprints_loads() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut level = level(stamp, &turret, &library);
    let service = library.service();
    let base_file = service
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let level_id = AssetUUID::new_v5("scenes/level.kscene");

    let barrel = entity(
        &level.world,
        PersistentId::within(level.imprint, turret.barrel),
    );
    level
        .world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .z = 9.0;
    let save_file = service
        .save_game(
            &level.world,
            level_id,
            &base_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");
    let save = read_save_file(&save_file).expect("the save reads");
    assert!(
        save.sheet.drawn.entities.is_empty() && save.imprints.is_empty(),
        "the scene's members are not the game's: {:?}, {:?}",
        save.sheet.drawn,
        save.imprints
    );
    assert!(save.sheet.erased.is_empty(), "{:?}", save.sheet.erased);
    let changed: Vec<_> = save
        .sheet
        .traits
        .iter()
        .map(|column| {
            let place = format!("{}.{}", column.component, column.path);
            (place, column.rows.clone())
        })
        .collect();
    assert_eq!(
        changed,
        [(
            "Transform.translation".to_owned(),
            vec![PersistentId::within(level.imprint, turret.barrel)]
        )],
        "only the barrel moved"
    );

    let mut dst = bystander_world();
    service
        .load_game(&mut dst, &save_file, level_id, &base_file)
        .expect("the game loads");
    assert_eq!(observed(&dst), observed(&level.world));

    let edited = Library::default().with(stamp, renamed_sight(&turret));
    let mut dst = World::new();
    edited
        .service()
        .load_game(&mut dst, &save_file, level_id, &base_file)
        .expect("the game loads over the edited stamp");
    let sight = entity(&dst, PersistentId::within(level.imprint, turret.sight));
    assert_eq!(dst.get::<Name>(sight).map(Name::as_str), Some("Sight Mk2"));
    let barrel = entity(&dst, PersistentId::within(level.imprint, turret.barrel));
    assert_eq!(
        dst.get::<Transform>(barrel).map(|t| t.translation),
        Some(Vec3::new(3.0, 1.0, 9.0))
    );
}

/// A project's stamps are its `.kstamp` files, read through its asset
/// service: the stamp a file holds, by the file's asset id; an error for an
/// id no file has. A scene saved and loaded through files with them follows
/// the stamp file as it is on disk when the scene is opened.
#[test]
fn a_projects_stamps_are_read_through_its_asset_service() {
    let project = tempfile::tempdir().expect("a temporary project");
    let assets = project.path().join("assets");
    std::fs::create_dir_all(assets.join("stamps")).expect("the stamp folder");
    std::fs::create_dir_all(assets.join("scenes")).expect("the scene folder");
    let turret = turret();
    let write_stamp = |record: &SceneRecord| {
        let file = write_scene_file(record, &CompactEncoding).expect("the stamp writes");
        std::fs::write(assets.join("stamps").join("turret.kstamp"), file.to_bytes())
            .expect("the stamp file is written");
    };
    write_stamp(&turret.record);

    let registry = AssetIdRegistry::load_or_unread(&khora_io::trust::FileGuard::new(
        project.path(),
        khora_io::trust::Trust::Project,
        khora_io::trust::Refusals::detached(),
    ));
    let assets_service =
        AssetService::open_loose_files(project.path(), &registry, Arc::new(MetricsRegistry::new()))
            .expect("the project opens");
    let assets_service = Arc::new(Mutex::new(assets_service));
    let stamps = AssetStamps::new(Arc::clone(&assets_service));
    let stamp = AssetUUID::new_v5("stamps/turret.kstamp");
    assert_eq!(stamps.stamp(stamp), Ok(turret.record.clone()));
    assert!(
        stamps.stamp(AssetUUID::new()).is_err(),
        "no file has that id"
    );

    let service = SerializationService::with_stamps(Arc::new(stamps));
    let level = level(
        stamp,
        &turret,
        &Library::default().with(stamp, turret.record.clone()),
    );
    let scene_path = assets.join("scenes").join("level.kscene");
    let file = service
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    std::fs::write(&scene_path, file.to_bytes()).expect("the scene file is written");

    let open = || {
        let bytes = std::fs::read(&scene_path).expect("the scene file reads");
        let file = SceneFile::from_bytes(&bytes).expect("a scene file");
        let mut world = World::new();
        service
            .replace_world(&file, &mut world)
            .expect("the scene loads");
        world
    };
    assert_eq!(observed(&open()), observed(&level.world));

    write_stamp(&renamed_sight(&turret));
    // What the editor's hot reload does with a changed stamp file.
    assets_service
        .lock()
        .expect("the asset service")
        .invalidate(&stamp);
    let world = open();
    let sight = entity(&world, PersistentId::within(level.imprint, turret.sight));
    assert_eq!(
        world.get::<Name>(sight).map(Name::as_str),
        Some("Sight Mk2")
    );
}

/// Takes field `field` out of `entity`'s `component` cell in `record`, as a
/// file written before the field was added holds it. Returns whether it did.
fn written_before_the_field(
    record: &mut SceneRecord,
    entity: PersistentId,
    component: &str,
    field: &str,
) -> bool {
    use khora_data::scene::record::Record;
    let mut taken = false;
    for page in &mut record.pages {
        let Some(column) = page.components.iter().position(|name| name == component) else {
            continue;
        };
        let Some(row) = page.rows.iter().position(|id| *id == entity) else {
            continue;
        };
        if let Record::Struct { fields, .. } = &mut page.columns[column][row] {
            let before = fields.len();
            fields.retain(|(name, _)| name != field);
            taken |= fields.len() != before;
        }
    }
    taken
}

/// **A game over an older stamp reports each adaptation once.** The turret
/// stamp was written before `Transform` had a `scale`: its barrel, which both
/// the scene and the game moved, lacks it. Loading the game defaults the
/// barrel's `scale` — the stamp is read to expand the scene, and the barrel
/// read again to lay on it what the game changed — and the report says so
/// once: one place, one adaptation.
#[test]
fn a_game_over_an_older_stamp_reports_each_adaptation_once() {
    use khora_data::scene::record::ReportKind;

    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut level = level(stamp, &turret, &library);
    let service = library.service();
    let base_file = service
        .save_world(&level.world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let barrel_id = PersistentId::within(level.imprint, turret.barrel);
    let barrel = entity(&level.world, barrel_id);
    level
        .world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .z = 9.0;
    let level_id = AssetUUID::new_v5("scenes/level.kscene");
    let save_file = service
        .save_game(
            &level.world,
            level_id,
            &base_file,
            SerializationGoal::EditorInterchange,
        )
        .expect("the game saves");

    let mut older_stamp = turret.record.clone();
    assert!(written_before_the_field(
        &mut older_stamp,
        turret.barrel,
        "Transform",
        "scale"
    ));

    let mut dst = World::new();
    let report = Library::default()
        .with(stamp, older_stamp)
        .service()
        .load_game(&mut dst, &save_file, level_id, &base_file)
        .unwrap_or_else(|e| panic!("the older game loads: {e}"));
    let defaulted: Vec<_> = report
        .entries
        .iter()
        .filter(|entry| {
            entry.entity == Some(barrel_id)
                && entry.component.as_deref() == Some("Transform")
                && entry.kind == ReportKind::Defaulted
        })
        .collect();
    assert_eq!(
        defaulted.len(),
        1,
        "the barrel's defaulted `scale` is reported once: {:?}",
        report.entries
    );
}
