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

//! Imprints a game made, saved and loaded through files and the service; and
//! what a caller is told when a stamp cannot be read, by a scene or by a game.

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{lay_stamp, lay_stamp_at, read_save_file, read_scene_file};
use khora_io::serialization::{SerializationService, SerializationServiceError};

use super::stamp_scenes::{bystander_world, entity, id, observed, renamed_sight, turret};
use super::stamp_scenes::{Library, Turret};

/// Every goal a record is written for.
const RECORD_GOALS: [SerializationGoal; 5] = [
    SerializationGoal::EditorInterchange,
    SerializationGoal::SmallestFileSize,
    SerializationGoal::HumanReadableDebug,
    SerializationGoal::LongTermStability,
    SerializationGoal::PortableBinary,
];

/// Returns `file` as read back from its own bytes.
fn on_disk(file: &SceneFile) -> SceneFile {
    SceneFile::from_bytes(&file.to_bytes()).expect("the file parses")
}

/// A game played on a level of one entity: it laid a turret, whose barrel it moved.
pub(super) struct Played {
    pub(super) world: World,
    pub(super) level: AssetUUID,
    pub(super) level_file: SceneFile,
    pub(super) turret: Turret,
    pub(super) stamp: AssetUUID,
    pub(super) library: Library,
    imprint: PersistentId,
}

impl Played {
    pub(super) fn new() -> Self {
        let turret = turret();
        let stamp = AssetUUID::new();
        let library = Library::default().with(stamp, turret.record.clone());
        let mut world = World::new();
        let ground = world.spawn((Transform::identity(), Name::new("Ground")));
        world.mark_authored(ground).expect("authored");
        let level_file = library
            .service()
            .save_world(&world, SerializationGoal::EditorInterchange)
            .expect("the level saves");

        let root = world.reserver().reserve();
        lay_stamp_at(&mut world, root, stamp, &library).expect("the game lays a turret");
        let imprint = id(&world, root);
        let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
        world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation
            .z = 9.0;
        Self {
            world,
            level: AssetUUID::new_v5("scenes/ground.kscene"),
            level_file,
            turret,
            stamp,
            library,
            imprint,
        }
    }

    /// The game saved by a service reading its stamps, as read back from the disk.
    pub(super) fn saved(&self, goal: SerializationGoal) -> SceneFile {
        let (file, left_out) = self.saved_reading(&self.library, goal);
        assert!(left_out.is_empty(), "{goal:?}: {left_out:?}");
        file
    }

    /// The game saved by a service reading the stamps of `library`, and what it left out.
    fn saved_reading(
        &self,
        library: &Library,
        goal: SerializationGoal,
    ) -> (SceneFile, Vec<ReportEntry>) {
        let (file, left_out) = library
            .service()
            .save_game_reporting(&self.world, self.level, &self.level_file, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not save: {e}"));
        (on_disk(&file), left_out)
    }
}

/// Asserts `left_out` says one thing: that the imprint at `root` was written
/// whole, for want of `stamp`.
fn assert_written_whole(left_out: &[ReportEntry], root: PersistentId, stamp: AssetUUID) {
    let [entry] = left_out else {
        panic!("one imprint was written whole: {left_out:?}");
    };
    assert_eq!(entry.entity, Some(root), "said of the imprint's root");
    assert_eq!(
        (entry.component.as_deref(), entry.path.as_str()),
        (None, "")
    );
    let ReportKind::WrittenWhole { reason } = &entry.kind else {
        panic!("not said to be written whole: {entry:?}");
    };
    assert!(
        reason.contains(&stamp.to_string()),
        "the reason does not name the stamp {stamp}: {reason}"
    );
}

/// An imprint the game made is a link in every encoding: corrected since the
/// save, its stamp corrects the copy, which keeps what the game did to it.
#[test]
fn an_imprint_made_in_play_follows_its_corrected_stamp_through_files() {
    let game = Played::new();
    let corrected = Library::default().with(game.stamp, renamed_sight(&game.turret));

    for goal in RECORD_GOALS {
        let save = game.saved(goal);
        let mut same = World::new();
        let report = game
            .library
            .service()
            .load_game(&mut same, &save, game.level, &game.level_file)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not load: {e}"));
        assert!(report.is_clean(), "{goal:?}: {report:?}");
        assert_eq!(observed(&same), observed(&game.world), "{goal:?}");

        let mut loaded = bystander_world();
        corrected
            .service()
            .load_game(&mut loaded, &save, game.level, &game.level_file)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not load: {e}"));
        let within = |inner| entity(&loaded, PersistentId::within(game.imprint, inner));
        assert_eq!(
            loaded
                .get::<Name>(within(game.turret.sight))
                .map(Name::as_str),
            Some("Sight Mk2"),
            "{goal:?}: the correction"
        );
        assert_eq!(
            loaded
                .get::<Transform>(within(game.turret.barrel))
                .map(|t| t.translation),
            Some(Vec3::new(0.0, 1.0, 9.0)),
            "{goal:?}: what the game moved"
        );
        assert_eq!(loaded.iter_entities().count(), 4, "{goal:?}");
    }
}

/// A scene's caller is told which imprint was saved whole and why; the other
/// imprints stay links, and that one is a link again once its stamp is back.
#[test]
fn a_scene_save_says_which_imprint_it_wrote_whole() {
    let turret = turret();
    let (known, lost) = (AssetUUID::new(), AssetUUID::new());
    let all = Library::default()
        .with(known, turret.record.clone())
        .with(lost, turret.record.clone());
    let without = Library::default().with(known, turret.record.clone());
    let mut world = World::new();
    let linked = lay_stamp(&mut world, known, &all).expect("the turret instantiates");
    let whole = lay_stamp(&mut world, lost, &all).expect("the turret instantiates");
    let (linked, whole) = (id(&world, linked), id(&world, whole));

    for goal in RECORD_GOALS {
        let (file, left_out) = without
            .service()
            .save_world_reporting(&world, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the scene does not save: {e}"));

        assert_written_whole(&left_out, whole, lost);
        let record = read_scene_file(&on_disk(&file)).expect("the file reads");
        let links: Vec<_> = record.imprints.iter().map(|link| link.root).collect();
        assert_eq!(links, [linked], "{goal:?}: the readable one stays a link");

        let mut loaded = World::new();
        without
            .service()
            .replace_world(&on_disk(&file), &mut loaded)
            .unwrap_or_else(|e| panic!("{goal:?}: the scene does not load: {e}"));
        assert_eq!(observed(&loaded), observed(&world), "{goal:?}");

        let (again, left_out) = all
            .service()
            .save_world_reporting(&loaded, goal)
            .unwrap_or_else(|e| panic!("{goal:?}: the scene does not save again: {e}"));
        assert!(left_out.is_empty(), "{goal:?}: {left_out:?}");
        let record = read_scene_file(&again).expect("the file reads");
        assert_eq!(record.imprints.len(), 2, "{goal:?}: both are links again");
    }
}

/// A service made with nowhere to read stamps from says it of a scene's imprints too.
#[test]
fn a_scene_saved_without_a_stamp_source_says_what_it_wrote_whole() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");

    let (_, left_out) = SerializationService::new()
        .save_world_reporting(&world, SerializationGoal::HumanReadableDebug)
        .expect("the scene saves");
    assert_written_whole(&left_out, id(&world, root), stamp);
}

/// A game's caller is told the same of an imprint the game made: the copy is
/// in the save whole, and loads where no stamp can be read.
#[test]
fn a_game_save_says_which_imprint_it_wrote_whole() {
    let game = Played::new();

    for goal in RECORD_GOALS {
        let (file, left_out) = game.saved_reading(&Library::default(), goal);

        assert_written_whole(&left_out, game.imprint, game.stamp);
        let save = read_save_file(&file).expect("the save reads");
        assert!(save.imprints.is_empty(), "{goal:?}: {:?}", save.imprints);

        let mut loaded = World::new();
        SerializationService::new()
            .load_game(&mut loaded, &file, game.level, &game.level_file)
            .unwrap_or_else(|e| panic!("{goal:?}: the game does not load: {e}"));
        assert_eq!(observed(&loaded), observed(&game.world), "{goal:?}");
    }
}

/// A save that links to a stamp nothing holds is refused whole: the refusal
/// names the stamp, and the world is left as it was.
#[test]
fn a_save_whose_stamp_is_missing_is_refused() {
    let game = Played::new();
    let save = game.saved(SerializationGoal::EditorInterchange);

    for (case, service) in [
        ("no stamp source", SerializationService::new()),
        ("a source without it", Library::default().service()),
    ] {
        let mut world = bystander_world();
        let before = (observed(&world), world.iter_entities().collect::<Vec<_>>());

        let refusal = service
            .load_game(&mut world, &save, game.level, &game.level_file)
            .expect_err("a game whose stamp is missing is refused");

        assert!(
            matches!(refusal, SerializationServiceError::LoadFailed(_)),
            "{case}: {refusal:?}"
        );
        let message = refusal.to_string();
        assert!(
            message.contains(&game.stamp.to_string()),
            "{case}: the refusal does not name the stamp: {message}"
        );
        let after = (observed(&world), world.iter_entities().collect::<Vec<_>>());
        assert_eq!(after, before, "{case}: the world changed");
    }
}
