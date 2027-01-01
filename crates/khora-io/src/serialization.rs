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

//! The scene serialization service: scenes and game saves written in the
//! encoding a [`SerializationGoal`] calls for, and loaded atomically.
//!
//! See the book: concepts/serialization.md, "One service, one file format".

use std::sync::Arc;

use khora_core::asset::{kinds, AssetUUID};
use khora_core::ecs::ReservationHold;
use khora_core::scene::{SceneFile, SerializationGoal, SCENE_FORMAT_VERSION};
use khora_data::ecs::World;
use khora_data::scene::record::{LoadReport, ReportEntry};
use khora_data::scene::snapshot::{
    prepare_snapshot, prepare_snapshot_with, write_snapshot, SNAPSHOT_ENCODING_ID,
};
use khora_data::scene::StampAsset;
use khora_data::scene::{
    capture_world_reporting, collapse_reporting, encoding_of, expand_reporting, prepare,
    prepare_save_with, prepare_with, read_into, read_scene_file, write_game, write_scene_file,
    CompactEncoding, GameToOpen, GameToSave, GameZones, Identity, LoadCatalog, LoadFailure,
    MsgPackEncoding, NoLevels, NoStamps, Prepared, SaveError, SaveFile, SaveOpenError,
    SceneEncoding, SceneFileReadError, SceneRecord, SectionUnread, StampSource, TextEncoding,
};

pub use super::asset_stamps::AssetStamps;
pub use super::reader_stamps::ReaderStamps;
use crate::asset::AssetService;
use crate::game_saves::SaveUnreadable;

/// Scene format version produced by today's writers.
pub const CURRENT_SCENE_VERSION: u32 = SCENE_FORMAT_VERSION as u32;

/// An error that can occur within the `SerializationService`.
#[derive(Debug)]
pub enum SerializationServiceError {
    /// The world could not be written.
    SaveFailed(SaveError),
    /// The file could not be read: an older or newer format, an encoding
    /// this engine does not have, or a payload that does not decode.
    ReadFailed(SceneFileReadError),
    /// The file was read, but loading it was refused; the world is unchanged.
    LoadFailed(LoadFailure),
    /// The game save was taken against another level than the one given; the world is unchanged.
    OtherLevel {
        /// The level the save was taken against; `None` for a game all in zones.
        saved: Option<AssetUUID>,
        /// The level given to lay it over.
        loaded: Option<AssetUUID>,
    },
    /// The file could not be written; the former one stands.
    NotWritten {
        /// The file.
        path: std::path::PathBuf,
        /// Why.
        error: std::io::Error,
    },
    /// The file of a game save could not be read.
    NotRead {
        /// The file.
        path: std::path::PathBuf,
        /// Why.
        why: SaveUnreadable,
        /// Where the save it replaced is, when that one reads.
        former: Option<std::path::PathBuf>,
    },
    /// What the game keeps outside its world was not read; nothing has changed.
    SectionUnread(SectionUnread),
}

impl SerializationServiceError {
    /// Returns every stamp and level a load lacked, for it to be asked again without them.
    ///
    /// None for what failed otherwise.
    pub fn missing(&self) -> &[AssetUUID] {
        match self {
            Self::LoadFailed(failure) => &failure.missing,
            _ => &[],
        }
    }
}

impl std::fmt::Display for SerializationServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SaveFailed(error) => write!(f, "the scene could not be saved: {error}"),
            Self::ReadFailed(error) => write!(f, "the scene file could not be read: {error}"),
            Self::LoadFailed(failure) => write!(f, "the scene was not loaded: {}", failure.message),
            Self::OtherLevel { saved, loaded } => {
                let named = |level: &Option<AssetUUID>| {
                    level.map_or_else(|| "none".to_owned(), |level| format!("the level {level}"))
                };
                let (saved, loaded) = (named(saved), named(loaded));
                write!(
                    f,
                    "the game was not loaded: it was saved in {saved}, not in {loaded}"
                )
            }
            Self::NotWritten { path, error } => {
                write!(f, "{} could not be written: {error}", path.display())
            }
            Self::NotRead { path, why, former } => {
                write!(f, "{} could not be read: {why}", path.display())?;
                match former {
                    Some(former) => write!(f, "; the former save, {}, reads", former.display()),
                    None => Ok(()),
                }
            }
            Self::SectionUnread(unread) => write!(f, "the game was not loaded: {unread}"),
        }
    }
}

impl std::error::Error for SerializationServiceError {}

/// The serialization service, built where it is needed: it holds only where stamps are read from.
///
/// Without a stamp source, imprints are saved expanded, keeping the
/// ids that tie them to their imprint, and a scene that links to stamps
/// cannot be loaded.
#[derive(Default)]
pub struct SerializationService {
    stamps: Option<Arc<dyn StampSource + Send + Sync>>,
}

impl std::fmt::Debug for SerializationService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerializationService")
            .field("reads_stamps", &self.stamps.is_some())
            .finish()
    }
}

impl SerializationService {
    /// Creates the service.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the service, reading the stamps a scene links to from `source`.
    ///
    /// Imprints are saved as links, and loaded expanded from the
    /// stamps as they are now.
    pub fn with_stamps(source: Arc<dyn StampSource + Send + Sync>) -> Self {
        Self {
            stamps: Some(source),
        }
    }

    /// Returns where this service reads stamps from.
    fn stamps(&self) -> &dyn StampSource {
        match &self.stamps {
            Some(source) => source.as_ref(),
            None => &NoStamps,
        }
    }

    /// Returns the record encoding `goal` calls for; `None` for `FastestLoad`, a snapshot.
    fn encoding_for(goal: SerializationGoal) -> Option<&'static dyn SceneEncoding> {
        match goal {
            SerializationGoal::HumanReadableDebug | SerializationGoal::LongTermStability => {
                Some(&TextEncoding)
            }
            SerializationGoal::SmallestFileSize | SerializationGoal::EditorInterchange => {
                Some(&CompactEncoding)
            }
            SerializationGoal::PortableBinary => Some(&MsgPackEncoding),
            SerializationGoal::FastestLoad => None,
        }
    }

    /// Saves the current state of the `World` based on a high-level goal.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::SaveFailed`] when the world cannot be
    /// captured or encoded.
    pub fn save_world(
        &self,
        world: &World,
        goal: SerializationGoal,
    ) -> Result<SceneFile, SerializationServiceError> {
        self.save_world_reporting(world, goal).map(|(file, _)| file)
    }

    /// Saves as [`save_world`](Self::save_world), and returns what the save left out.
    ///
    /// A component the save cannot write, such as a mesh made in code, is
    /// reported [`ReportKind::NotSaved`](khora_data::scene::record::ReportKind::NotSaved)
    /// on its entity; the entity is saved without it. An imprint whose stamp cannot
    /// be read is saved whole, reported
    /// [`ReportKind::WrittenWhole`](khora_data::scene::record::ReportKind::WrittenWhole).
    ///
    /// # Errors
    ///
    /// As [`save_world`](Self::save_world).
    pub fn save_world_reporting(
        &self,
        world: &World,
        goal: SerializationGoal,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        Self::save(world, goal, self.stamps())
    }

    /// Saves as [`save_world`](Self::save_world), linking to the stamps `stamps` reads.
    ///
    /// # Errors
    ///
    /// As [`save_world`](Self::save_world).
    pub fn save_world_with(
        &self,
        world: &World,
        goal: SerializationGoal,
        stamps: &dyn StampSource,
    ) -> Result<SceneFile, SerializationServiceError> {
        Self::save(world, goal, stamps).map(|(file, _)| file)
    }

    /// Saves `world` for `goal`, linking to the stamps `stamps` reads, and
    /// returns what the save left out.
    fn save(
        world: &World,
        goal: SerializationGoal,
        stamps: &dyn StampSource,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        let encoding = match Self::encoding_for(goal) {
            Some(encoding) => encoding,
            None => match write_snapshot(world, stamps) {
                // A snapshot keeps every value: it leaves nothing out.
                Ok(file) => return Ok((file, Vec::new())),
                // A component no fingerprint can guard is never snapshotted:
                // the world is saved as a compact record instead — slower to
                // load, read by any build.
                Err(SaveError::Unguarded(component)) => {
                    log::warn!(
                        "`{component}` cannot be snapshotted; saved as a compact record instead"
                    );
                    &CompactEncoding
                }
                Err(error) => return Err(SerializationServiceError::SaveFailed(error)),
            },
        };
        let (record, mut left_out) =
            capture_world_reporting(world).map_err(SerializationServiceError::SaveFailed)?;
        // A stamp that cannot be read cannot be linked to: its imprint is
        // saved whole, and links again once the stamp is back.
        let (record, whole) = collapse_reporting(&record, stamps, &left_out)
            .map_err(SerializationServiceError::SaveFailed)?;
        left_out.extend(whole);
        write_scene_file(&record, encoding)
            .map(|file| (file, left_out))
            .map_err(|error| SerializationServiceError::SaveFailed(SaveError::Encoding(error.0)))
    }

    /// Reads and stages the scene `file` holds, in the encoding its header names, adding nothing.
    fn prepare_file(
        file: &SceneFile,
        world: &mut World,
        stamps: &dyn StampSource,
    ) -> Result<(Prepared, Vec<ReportEntry>), SerializationServiceError> {
        if encoding_of(file) == SNAPSHOT_ENCODING_ID {
            // The load keeps its file to be prepared again; the bytes are
            // copied once, a small part of reading them.
            return prepare_snapshot(world, Arc::new(file.clone()))
                .map(|prepared| (prepared, Vec::new()))
                .map_err(SerializationServiceError::LoadFailed);
        }
        let record = read_scene_file(file).map_err(SerializationServiceError::ReadFailed)?;
        let (record, mut left_out) = read_into(&world.load_catalog(), record);
        let (record, expansion) = Self::expanded(record, stamps)?;
        left_out.extend(expansion);
        prepare(world, record)
            .map(|prepared| (prepared, left_out))
            .map_err(SerializationServiceError::LoadFailed)
    }

    /// Prepares as `prepare_file` without the world, on any thread.
    ///
    /// What it reads of the world is `catalog`; the ids it reserves are held by
    /// `hold` until the load is committed, abandoned or dropped.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::ReadFailed`] when `file` cannot be read, and
    /// [`SerializationServiceError::LoadFailed`] when its stamps cannot be
    /// expanded or the record does not fit `catalog`.
    pub(crate) fn prepare_file_with(
        file: Arc<SceneFile>,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        stamps: &dyn StampSource,
    ) -> Result<(Prepared, Vec<ReportEntry>), SerializationServiceError> {
        if encoding_of(&file) == SNAPSHOT_ENCODING_ID {
            return prepare_snapshot_with(catalog, hold, file)
                .map(|prepared| (prepared, Vec::new()))
                .map_err(SerializationServiceError::LoadFailed);
        }
        let record = read_scene_file(&file).map_err(SerializationServiceError::ReadFailed)?;
        let (record, mut left_out) = read_into(catalog, record);
        let (record, expansion) = Self::expanded(record, stamps)?;
        left_out.extend(expansion);
        prepare_with(catalog, hold, record)
            .map(|prepared| (prepared, left_out))
            .map_err(SerializationServiceError::LoadFailed)
    }

    /// Prepares the game `game` holds without the world, on any thread, and returns its zones.
    ///
    /// Read against `catalog`, its ids held by `hold`; returns what reading,
    /// expanding and merging adapted too.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::ReadFailed`] when a file cannot be read,
    /// [`SerializationServiceError::OtherLevel`] when the save was not taken against
    /// the level given, and [`SerializationServiceError::LoadFailed`] when the stamps or the
    /// level of a zone cannot be read, the save does not merge, or the result does not fit
    /// `catalog`.
    pub(crate) fn prepare_save(
        game: GameToOpen<'_>,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        stamps: &dyn StampSource,
    ) -> Result<(Prepared, Vec<ReportEntry>, GameZones), SerializationServiceError> {
        prepare_save_with(catalog, hold, game, stamps).map_err(|error| match error {
            SaveOpenError::Read(error) => SerializationServiceError::ReadFailed(error),
            SaveOpenError::OtherLevel { saved, loaded } => {
                SerializationServiceError::OtherLevel { saved, loaded }
            }
            SaveOpenError::Load(failure) => SerializationServiceError::LoadFailed(failure),
        })
    }

    /// Writes `game` for `goal`, and returns what the save left out.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::ReadFailed`] when the file of its level cannot be read, and
    /// [`SerializationServiceError::SaveFailed`] when it cannot be expanded, captured or encoded.
    pub(crate) fn write_game(
        game: GameToSave<'_>,
        goal: SerializationGoal,
        stamps: &dyn StampSource,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        let encoding = Self::encoding_for(goal).unwrap_or(&CompactEncoding);
        write_game(game, encoding, stamps).map_err(|error| match error {
            SaveError::Level(error) => SerializationServiceError::ReadFailed(error),
            error => SerializationServiceError::SaveFailed(error),
        })
    }

    /// Returns `record` with its imprints expanded, and what their merges left out.
    fn expanded(
        record: SceneRecord,
        stamps: &dyn StampSource,
    ) -> Result<(SceneRecord, Vec<ReportEntry>), SerializationServiceError> {
        if record.imprints.is_empty() {
            return Ok((record, Vec::new()));
        }
        expand_reporting(&record, stamps).map_err(SerializationServiceError::LoadFailed)
    }

    /// Brings the scene `file` holds into `world`, beside what is already there.
    ///
    /// # Errors
    ///
    /// When it cannot be loaded; `world` is then exactly as it was.
    pub fn load_world(
        &self,
        file: &SceneFile,
        world: &mut World,
    ) -> Result<LoadReport, SerializationServiceError> {
        self.load_world_with(file, world, self.stamps())
    }

    /// Loads as [`load_world`](Self::load_world), expanding the stamps `stamps` reads.
    ///
    /// # Errors
    ///
    /// As [`load_world`](Self::load_world).
    pub fn load_world_with(
        &self,
        file: &SceneFile,
        world: &mut World,
        stamps: &dyn StampSource,
    ) -> Result<LoadReport, SerializationServiceError> {
        let (prepared, left_out) = Self::prepare_file(file, world, stamps)?;
        let mut report = prepared.commit(world, Identity::Keep).report;
        report.entries.extend(left_out);
        Ok(report)
    }

    /// Replaces everything in `world` with the scene `file` holds.
    ///
    /// The old entities are gone before the new ones arrive, so every saved
    /// identity is restored as saved.
    ///
    /// # Errors
    ///
    /// When it cannot be loaded; `world` is then exactly as it was.
    pub fn replace_world(
        &self,
        file: &SceneFile,
        world: &mut World,
    ) -> Result<LoadReport, SerializationServiceError> {
        self.replace_world_with(file, world, self.stamps())
    }

    /// Replaces as [`replace_world`](Self::replace_world), expanding the stamps `stamps` reads.
    ///
    /// # Errors
    ///
    /// As [`replace_world`](Self::replace_world).
    pub fn replace_world_with(
        &self,
        file: &SceneFile,
        world: &mut World,
        stamps: &dyn StampSource,
    ) -> Result<LoadReport, SerializationServiceError> {
        let (prepared, left_out) = Self::prepare_file(file, world, stamps)?;
        let restore = |laid| stamps.restore(laid);
        let mut report = Self::replace_with(prepared, world, restore);
        report.entries.extend(left_out);
        Ok(report)
    }

    /// Empties `world`, then commits `prepared` into it, keeping every recorded identity.
    ///
    /// `restore` takes the stamps a snapshot's imprints were laid from.
    pub(crate) fn replace_with(
        mut prepared: Prepared,
        world: &mut World,
        restore: impl FnOnce(Vec<(AssetUUID, SceneRecord)>),
    ) -> LoadReport {
        let old: Vec<_> = world.iter_entities().collect();
        for entity in old {
            world.despawn(entity);
        }
        world.forget_sleepers();
        let laid = prepared.take_stamps();
        let report = prepared.commit(world, Identity::Keep).report;
        restore(laid);
        report
    }

    /// Saves the game `world` is running, as its differences from the level `base_file` holds.
    ///
    /// `level` names that level. A `FastestLoad` goal is written compactly:
    /// a snapshot refuses the engine-written state a save keeps.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::ReadFailed`] when `base_file` cannot be read, and
    /// [`SerializationServiceError::SaveFailed`] when it cannot be expanded, or the save
    /// cannot be captured or encoded.
    pub fn save_game(
        &self,
        world: &World,
        level: AssetUUID,
        base_file: &SceneFile,
        goal: SerializationGoal,
    ) -> Result<SceneFile, SerializationServiceError> {
        self.save_game_reporting(world, level, base_file, goal)
            .map(|(file, _)| file)
    }

    /// Saves as [`save_game`](Self::save_game), and returns what the save left out.
    ///
    /// A value only the session holds (a mesh made in code) is never written:
    /// it is reported `NotSaved` on its entity. An imprint the game made whose stamp
    /// cannot be read is saved whole, reported `WrittenWhole` on its root.
    ///
    /// # Errors
    ///
    /// As [`save_game`](Self::save_game).
    pub fn save_game_reporting(
        &self,
        world: &World,
        level: AssetUUID,
        base_file: &SceneFile,
        goal: SerializationGoal,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        let game = GameToSave {
            world,
            level: Some((level, base_file)),
            zones: &GameZones::default(),
            levels: &NoLevels,
        };
        Self::write_game(game, goal, self.stamps())
    }

    /// Replaces everything in `world` with the game `save_file` holds, over a level.
    ///
    /// `base_file` holds the level, as it is today, and `level` names it.
    /// See the book: concepts/saves.md, "Loading a save: a three-way merge".
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::OtherLevel`] when the save was taken against another
    /// level, and as a scene when it cannot be loaded, or for a game that opened zones, which
    /// [`SceneLoadHub::load_game`](crate::scene_loads::SceneLoadHub::load_game) loads;
    /// `world` is then exactly as it was.
    pub fn load_game(
        &self,
        world: &mut World,
        save_file: &SceneFile,
        level: AssetUUID,
        base_file: &SceneFile,
    ) -> Result<LoadReport, SerializationServiceError> {
        let game = GameToOpen {
            save: save_file,
            level: Some((level, base_file)),
            levels: &NoLevels,
            without: &[],
        };
        let (catalog, hold) = (world.load_catalog(), world.hold_freed());
        let prepared = Self::prepare_save(game, &catalog, hold, self.stamps())?;
        let (prepared, left_out, zones) = prepared;
        if !(zones.open.is_empty() && zones.closed.is_empty()) {
            let failure = LoadFailure::new("the game opened zones: a SceneLoadHub loads it");
            return Err(SerializationServiceError::LoadFailed(failure));
        }
        let restore = |laid| self.stamps().restore(laid);
        let mut report = Self::replace_with(prepared, world, restore);
        report.entries.extend(left_out);
        Ok(report)
    }

    /// Returns the level a game save was taken against; `None` for a game all in zones.
    ///
    /// # Errors
    ///
    /// [`SerializationServiceError::ReadFailed`] when `save_file` is no game save.
    pub fn saved_level(
        &self,
        save_file: &SceneFile,
    ) -> Result<Option<AssetUUID>, SerializationServiceError> {
        SaveFile::read(save_file)
            .map(|save| save.level)
            .map_err(SerializationServiceError::ReadFailed)
    }
}

/// Returns the stamp `id` names in `assets`, decoded once and kept until `assets` invalidates it.
///
/// # Errors
///
/// When `id` names no asset, or one of another type, or a stamp that cannot
/// be read or decoded.
pub fn read_stamp(assets: &mut AssetService, id: AssetUUID) -> Result<SceneRecord, String> {
    match assets.index().get_metadata(&id) {
        Some(metadata) if metadata.kind == kinds::STAMP => {}
        Some(metadata) => {
            return Err(format!(
                "the asset {id} is a {}, not a stamp",
                metadata.kind
            ))
        }
        None => return Err(format!("the project holds no asset {id}")),
    }
    let stamp = assets
        .load::<StampAsset>(&id)
        .map_err(|error| error.to_string())?;
    Ok(stamp.0.clone())
}

/// Returns the identities of every stamp `assets` indexes.
pub fn stamp_catalog(assets: &AssetService) -> std::collections::BTreeSet<AssetUUID> {
    assets
        .index()
        .iter_all()
        .filter(|metadata| metadata.kind == kinds::STAMP)
        .map(|metadata| metadata.uuid)
        .collect()
}

#[cfg(test)]
mod tests {
    use khora_core::ecs::ZoneId;
    use khora_core::renderer::api::gpu_scene::Mesh;
    use khora_data::ecs::{Name, Transform};
    use khora_data::scene::NoStamps;

    use super::*;

    /// Returns a world of one authored entity per name.
    fn world_of(names: &[&str]) -> World {
        let mut world = World::new();
        for name in names {
            let entity = world.spawn((Transform::identity(), Name::new((*name).to_owned())));
            world.mark_authored(entity).expect("authored");
        }
        world
    }

    /// Returns the names of `world`'s entities, sorted.
    fn names(world: &World) -> Vec<String> {
        let mut names: Vec<String> = world
            .iter_entities()
            .filter_map(|entity| world.get::<Name>(entity))
            .map(|name| name.as_str().to_owned())
            .collect();
        names.sort();
        names
    }

    /// Saving with a stamp source holding no stamp writes the scene as `save_world` does.
    #[test]
    fn save_world_with_no_stamps_writes_what_save_world_writes() {
        let world = world_of(&["Hero"]);
        let service = SerializationService::new();
        let goal = SerializationGoal::HumanReadableDebug;

        let with = service
            .save_world_with(&world, goal, &NoStamps)
            .expect("the world saves");
        let plain = service.save_world(&world, goal).expect("the world saves");

        assert_eq!(with.to_bytes(), plain.to_bytes());
    }

    /// A scene save reports a mesh made in code left out; a snapshot keeps it
    /// and reports nothing.
    #[test]
    fn save_world_reporting_reports_what_a_scene_leaves_out_and_a_snapshot_keeps() {
        let mut world = world_of(&["Hero"]);
        let made = world.spawn((
            Transform::identity(),
            khora_data::ecs::AssetRef::<Mesh>::Made(khora_core::asset::AssetUUID::new()),
        ));
        let id = world.mark_authored(made).expect("authored");
        let service = SerializationService::new();

        let (_, scene) = service
            .save_world_reporting(&world, SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        let (_, snapshot) = service
            .save_world_reporting(&world, SerializationGoal::FastestLoad)
            .expect("the snapshot saves");

        assert!(
            scene.iter().any(|entry| entry.entity == Some(id)
                && entry.kind == khora_data::scene::record::ReportKind::NotSaved),
            "the scene save does not report the mesh made in code: {scene:?}"
        );
        assert!(
            snapshot.is_empty(),
            "a snapshot left something out: {snapshot:?}"
        );
    }

    /// A game save reports a mesh made in code it leaves out.
    #[test]
    fn save_game_reporting_reports_a_mesh_made_in_code_left_out() {
        let mut world = world_of(&["Hero"]);
        let service = SerializationService::new();
        let base = service
            .save_world(&world, SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        let hero = world.iter_entities().next().expect("the hero");
        world
            .add_component(
                hero,
                khora_data::ecs::AssetRef::<Mesh>::Made(khora_core::asset::AssetUUID::new()),
            )
            .expect("the hero takes a mesh");

        let (_, left_out) = service
            .save_game_reporting(
                &world,
                khora_core::asset::AssetUUID::new(),
                &base,
                SerializationGoal::EditorInterchange,
            )
            .expect("the game saves");

        assert!(
            left_out
                .iter()
                .any(|entry| entry.entity == world.persistent_id(hero)
                    && entry.kind == khora_data::scene::record::ReportKind::NotSaved),
            "the game save does not report the mesh made in code: {left_out:?}"
        );
    }

    /// A save prepared over another level than its own is refused, naming both,
    /// and gives back the ids held for it; over its own level it is prepared.
    #[test]
    fn a_prepared_save_of_another_level_is_refused() {
        let service = SerializationService::new();
        let (level, other) = (AssetUUID::new(), AssetUUID::new());
        let playing = world_of(&["Hero"]);
        let base = service
            .save_world(&playing, SerializationGoal::EditorInterchange)
            .expect("the level saves");
        let save = service
            .save_game(&playing, level, &base, SerializationGoal::EditorInterchange)
            .expect("the game saves");
        let mut world = world_of(&["Kept"]);
        let gone = world.spawn(Transform::identity());
        assert!(world.despawn(gone));
        let catalog = world.load_catalog();

        let over = |level| GameToOpen {
            save: &save,
            level: Some((level, &base)),
            levels: &NoLevels,
            without: &[],
        };
        let hold = world.hold_freed();
        let refused = SerializationService::prepare_save(over(other), &catalog, hold, &NoStamps);
        match refused {
            Err(SerializationServiceError::OtherLevel { saved, loaded }) => {
                assert_eq!((saved, loaded), (Some(level), Some(other)));
            }
            Err(refusal) => panic!("refused for another reason: {refusal}"),
            Ok(_) => panic!("a save of another level was prepared"),
        }
        assert_eq!(names(&world), ["Kept"]);
        assert_eq!(world.spawn(Transform::identity()).index, gone.index);

        let hold = world.hold_reservations();
        let prepared = SerializationService::prepare_save(over(level), &catalog, hold, &NoStamps);
        assert!(prepared.is_ok(), "refused over its own level");
    }

    /// The level a save names is the one it was saved against; a scene names none.
    #[test]
    fn saved_level_is_the_level_a_save_was_taken_against() {
        let service = SerializationService::new();
        let world = world_of(&["Hero"]);
        let level = AssetUUID::new();
        let goal = SerializationGoal::EditorInterchange;
        let base = service.save_world(&world, goal).expect("the level saves");
        let save = service
            .save_game(&world, level, &base, goal)
            .expect("the game saves");

        let saved = service.saved_level(&save).expect("a game save");
        assert_eq!(saved, Some(level));
        assert!(service.saved_level(&base).is_err(), "a scene is no save");
    }

    /// Loading with a stamp source adds the scene beside what the world holds.
    #[test]
    fn load_world_with_adds_the_scene_beside_the_world() {
        let service = SerializationService::new();
        let file = service
            .save_world(&world_of(&["Hero"]), SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        let mut world = world_of(&["Old"]);

        service
            .load_world_with(&file, &mut world, &NoStamps)
            .expect("the scene loads");

        assert_eq!(names(&world), ["Hero", "Old"]);
    }

    /// Replacing with a stamp source leaves only the scene in the world.
    #[test]
    fn replace_world_with_leaves_only_the_scene() {
        let service = SerializationService::new();
        let file = service
            .save_world(&world_of(&["Hero"]), SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        let mut world = world_of(&["Old"]);

        service
            .replace_world_with(&file, &mut world, &NoStamps)
            .expect("the scene loads");

        assert_eq!(names(&world), ["Hero"]);
    }

    /// **Replacing a world a zone was left of keeps the scene's identities**: no sleeper of the
    /// world replaced holds one back.
    #[test]
    fn replace_world_with_forgets_who_was_asleep() {
        let service = SerializationService::new();
        let mut world = world_of(&["Hero"]);
        let hero = world.iter_entities().next().expect("alive");
        let known = world.persistent_id(hero).expect("alive");
        let file = service
            .save_world(&world, SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        let wood = ZoneId::named("wood");
        assert!(world.move_to_zone(hero, Some(wood)));
        drop(world.take_zone_out(wood));

        service
            .replace_world_with(&file, &mut world, &NoStamps)
            .expect("the scene loads");

        assert!(world.entity_with_id(known).is_some());
        assert_eq!(world.asleep_count(), 0);
    }

    /// The goal picks the encoding; the format version is the one the
    /// engine reads.
    #[test]
    fn each_goal_names_its_encoding() {
        let world = World::new();
        let service = SerializationService::new();
        for (goal, id) in [
            (SerializationGoal::HumanReadableDebug, "KH_TEXT_V2"),
            (SerializationGoal::LongTermStability, "KH_TEXT_V2"),
            (SerializationGoal::EditorInterchange, "KH_COMPACT_V2"),
            (SerializationGoal::SmallestFileSize, "KH_COMPACT_V2"),
            (SerializationGoal::FastestLoad, "KH_SNAPSHOT_V1"),
            (SerializationGoal::PortableBinary, "KH_MSGPACK_V2"),
        ] {
            let file = service
                .save_world(&world, goal)
                .expect("an empty world saves");
            let written = String::from_utf8_lossy(&file.header.encoding_id);
            assert_eq!(written.trim_end_matches('\0'), id, "{goal:?}");
            assert_eq!(file.header.format_version, SCENE_FORMAT_VERSION);
        }
    }
}
