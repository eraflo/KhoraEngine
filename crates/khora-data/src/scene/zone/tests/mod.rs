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

//! Levels opened as zones of a world, left, and opened again over what they kept.

mod asleep;
mod away;
mod fits;
mod gone;
mod opening;
mod sheets;
mod travellers;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::{prepare_zone_with, ZoneOpening, ZoneSheet};
use crate::ecs::{Children, Name, Transform, Traveller, World};
use crate::scene::record::ReportEntry;
use crate::scene::sheet::tests::{at, edited, id, level, place};
use crate::scene::{
    collapse, write_scene_file, CompactEncoding, Identity, LoadFailure, NoLevels, Prepared,
    SceneRecord, StampSource,
};
use crate::tests::zone::zone;

/// The level every zone of these tests is opened from.
const LEVEL: &str = "levels/dungeon.kscene";

/// What a door is opened by.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct ZoneLock {
    key: Option<EntityId>,
}

thread_local! {
    /// Whether [`Ink`] refuses to be written on this thread.
    static DRY: Cell<bool> = const { Cell::new(false) };
}

/// A number that can be written while its thread's pen is not dry.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
struct Ink(u32);

impl Serialize for Ink {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if DRY.get() {
            return Err(serde::ser::Error::custom("the pen is dry"));
        }
        serializer.serialize_newtype_struct("Ink", &self.0)
    }
}

/// A component a test can keep from being written.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct ZoneLedger {
    ink: Ink,
}

/// The stamps' files, by their asset.
#[derive(Default)]
struct Files(BTreeMap<AssetUUID, SceneRecord>);

impl StampSource for Files {
    fn stamp(&self, stamp: AssetUUID) -> Result<SceneRecord, String> {
        let file = self.0.get(&stamp).cloned();
        file.ok_or_else(|| format!("no file for {stamp}"))
    }
}

/// Returns the scene file `record` is written to.
fn file(record: &SceneRecord) -> Arc<SceneFile> {
    Arc::new(write_scene_file(record, &CompactEncoding).expect("the level is written"))
}

/// Spawns the entity `n` of a level, called `name`, at `x`.
fn put(world: &mut World, n: u64, name: &str, x: f32) -> EntityId {
    let there = Transform::from_translation(Vec3::new(x, 0.0, 0.0));
    place(world, n, (there, Name::new(name)))
}

/// Makes `entity` the traveller called `name`.
fn make_traveller(world: &mut World, entity: EntityId, name: &str) {
    let name = name.to_owned();
    let known = world.add_component(entity, Traveller { name });
    known.expect("it was none");
}

/// A running world, the travellers it met and the stamps its levels link to.
#[derive(Default)]
struct Trip {
    world: World,
    had: BTreeSet<PersistentId>,
    stamps: Arc<Files>,
}

impl Trip {
    /// Prepares the opening of `record` as `zone`, over what `sheet` kept, to land later.
    fn try_prepare(
        &mut self,
        zone: ZoneId,
        record: &SceneRecord,
        sheet: Option<&ZoneSheet>,
    ) -> Result<(Prepared, Vec<ReportEntry>), LoadFailure> {
        let catalog = self.world.load_catalog();
        let hold = self.world.hold_reservations();
        let directory = self.world.directory();
        let opening = ZoneOpening {
            zone,
            level: AssetUUID::new_v5(LEVEL),
            file: &file(record),
            sheet,
            had: &self.had,
            directory: &directory,
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        prepare_zone_with(&catalog, hold, opening, &*self.stamps)
    }

    /// Opens `record` as `zone`, over what `sheet` kept; returns what the opening reported.
    fn try_open(
        &mut self,
        zone: ZoneId,
        record: &SceneRecord,
        sheet: Option<&ZoneSheet>,
    ) -> Result<Vec<ReportEntry>, LoadFailure> {
        let (prepared, mut said) = self.try_prepare(zone, record, sheet)?;
        let applied = prepared.commit(&mut self.world, Identity::Keep);
        said.extend(applied.report.entries);
        Ok(said)
    }

    /// Opens `record` as `zone`, and returns what the opening reported.
    #[track_caller]
    fn open(
        &mut self,
        zone: ZoneId,
        record: &SceneRecord,
        sheet: Option<&ZoneSheet>,
    ) -> Vec<ReportEntry> {
        self.try_open(zone, record, sheet)
            .unwrap_or_else(|failed| panic!("the zone opens: {failed}"))
    }

    /// Leaves `zone`, opened from `record`, and returns what it keeps; its entities sleep.
    fn leave(&mut self, zone: ZoneId, record: &SceneRecord) -> ZoneSheet {
        let gone = self.world.take_zone_out(zone);
        let directory = self.world.directory();
        ZoneSheet::of(
            &gone,
            AssetUUID::new_v5(LEVEL),
            file(record),
            self.stamps.clone(),
            directory,
        )
    }

    /// Returns the entity the level calls `n`, in `zone`.
    #[track_caller]
    fn at(&self, zone: ZoneId, n: u64) -> EntityId {
        self.known(PersistentId::within(zone.as_id(), id(n)))
    }

    /// Returns the entity known as `known`.
    #[track_caller]
    fn known(&self, known: PersistentId) -> EntityId {
        let entity = self.world.entity_with_id(known);
        entity.unwrap_or_else(|| panic!("no entity {known:?}"))
    }

    /// Returns the entities called `name`.
    fn called(&self, name: &str) -> Vec<EntityId> {
        let all = self.world.iter_entities();
        all.filter(|one| self.name(*one).as_deref() == Some(name))
            .collect()
    }

    fn name(&self, entity: EntityId) -> Option<String> {
        let name = self.world.get::<Name>(entity);
        name.map(|name| name.as_str().to_owned())
    }

    /// Returns where `entity` stands along x.
    #[track_caller]
    fn x(&self, entity: EntityId) -> f32 {
        let place = self.world.get::<Transform>(entity).expect("placed");
        place.translation.x
    }

    fn children(&self, entity: EntityId) -> Vec<EntityId> {
        let children = self.world.get::<Children>(entity);
        children.map_or_else(Vec::new, |children| children.0.clone())
    }
}
