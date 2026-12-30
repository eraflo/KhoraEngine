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

//! The ids asleep that no value names, found off the frame and given back on it.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, OnceLock};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::EntityReserver;
use khora_core::event::Supersedes;
use khora_core::sync::LockExt;

use super::sheet::said;
use super::ZoneSheet;
use crate::ecs::{
    ComponentKey, ComponentPage, ComponentVTable, DomainBitset, FieldKind, Sleepers, Tick, World,
    WorldPhoto,
};
use crate::scene::component_registration::{registration_for, ComponentRegistration};
use crate::scene::declared::write_value;
use crate::scene::record::{EntityRef, RecordError, ReferenceWriter};

/// A search for the ids asleep that no value of a world names, nor any sheet of its zones.
///
/// Its clones are one search: filed to be run on any thread, given back by whoever filed it.
#[derive(Debug, Clone)]
pub struct SleepSweep(Arc<Search>);

impl SleepSweep {
    /// Returns a search of `world` as it is now, and of `sheets`, those of its zones left.
    pub fn of(world: &mut World, sheets: Vec<Arc<ZoneSheet>>) -> Self {
        let numbers = sheets.iter().map(|sheet| sheet.sleepers().number);
        let sleepers = numbers.filter_map(|number| world.sleepers(number));
        Self(Arc::new(Search {
            sleepers: sleepers.collect(),
            world: world.reserver(),
            returned_at: world.returned_at(),
            named: OnceLock::new(),
            among: Mutex::new(Some(Among {
                photo: world.photo(),
                sheets,
            })),
        }))
    }

    /// Returns how many entities it has to read, none once done.
    pub fn entities(&self) -> usize {
        let among = self.0.among.lock_recovered();
        among.as_ref().map_or(0, |among| among.photo.entity_count())
    }

    /// Finds which ids are named; does nothing once done.
    ///
    /// A value that cannot be read names everyone: nothing is given back.
    pub fn run(&self) {
        let among = self.0.among.lock_recovered().take();
        let Some(among) = among else {
            return;
        };
        // A component that panics is one that cannot be read, dropped here or where it is read.
        let named = catch_unwind(AssertUnwindSafe(move || among.named()));
        let named = named.unwrap_or_else(|panic| Err(said(&*panic)));
        let named = named.map_err(|why| {
            log::warn!("the ids of the zones left are kept, some value could not be read: {why}");
        });
        // Set once: what it is read from is taken by one alone.
        let _ = self.0.named.set(named.ok());
    }

    /// Returns whether the search is done.
    pub fn is_done(&self) -> bool {
        self.0.named.get().is_some()
    }

    /// Gives `world` back the ids asleep since before the search that nothing names.
    ///
    /// Returns how many: none once the world went back since.
    pub fn give_back(&self, world: &mut World) -> usize {
        let search = &*self.0;
        let Some(Some(named)) = search.named.get() else {
            return 0;
        };
        let is_same = Arc::ptr_eq(&search.world, &world.reserver());
        if !is_same || search.returned_at != world.returned_at() {
            return 0;
        }
        let given = search.sleepers.iter().map(|sleepers| {
            world.let_sleepers_go(sleepers.number, |entity| !named.is_set(entity.index))
        });
        given.sum()
    }
}

impl Supersedes for SleepSweep {}

#[derive(Debug)]
struct Search {
    /// What is read, let go of once it was.
    among: Mutex<Option<Among>>,
    /// Those that slept as it began, zone by zone.
    sleepers: Vec<Sleepers>,
    /// The world searched, and when it last went back.
    world: Arc<EntityReserver>,
    returned_at: Tick,
    /// The indices of those named, once done; `None` when something could not be read.
    named: OnceLock<Option<DomainBitset>>,
}

/// What may name an entity asleep.
#[derive(Debug)]
struct Among {
    photo: WorldPhoto,
    sheets: Vec<Arc<ZoneSheet>>,
}

impl Among {
    /// Returns the indices of the entities asleep that something names.
    fn named(&self) -> Result<DomainBitset, String> {
        let mut names = Names {
            world: &self.photo,
            found: DomainBitset::new(),
        };
        for page in &self.photo.storage.pages {
            for key in page.keys.iter().chain(page.markers.keys()) {
                names.read_column(page, *key)?;
            }
        }
        for sheet in &self.sheets {
            sheet.write()?;
            for id in sheet.elsewhere() {
                if let Some(sleeper) = self.photo.sleeper_known_as(id) {
                    names.found.set(sleeper.index);
                }
            }
        }
        Ok(names.found)
    }
}

/// The entities asleep that the values read name.
struct Names<'w> {
    world: &'w World,
    found: DomainBitset,
}

impl Names<'_> {
    /// Reads every value of component `key` that `page` holds, if one can name an entity.
    fn read_column(&mut self, page: &ComponentPage, key: ComponentKey) -> Result<(), String> {
        let Some(vtable) = self.world.components().vtable(key) else {
            return Ok(());
        };
        let Some(reader) = Reader::of(key, vtable) else {
            return Ok(());
        };
        for row in 0..page.row_count() {
            let Some((column, at)) = page.cell(key, row) else {
                continue;
            };
            let read = match reader {
                Reader::Rust(reg) => (reg.column_to_record)(column, at, self),
                Reader::Declared(vtable) => write_value(vtable, column, at, self),
            };
            read.map_err(|error: RecordError| format!("`{}`: {error}", vtable.name))?;
        }
        Ok(())
    }
}

impl ReferenceWriter for Names<'_> {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        if self.world.is_asleep(entity) {
            self.found.set(entity.index);
        }
        EntityRef::Outside
    }
}

/// How the values of a component that can name an entity are read.
#[derive(Clone, Copy)]
enum Reader<'w> {
    Rust(&'static ComponentRegistration),
    Declared(&'w ComponentVTable),
}

impl<'w> Reader<'w> {
    /// Returns how to read component `key`; `None` for one that cannot name an entity, or that
    /// nothing outside its own code can read.
    fn of(key: ComponentKey, vtable: &'w ComponentVTable) -> Option<Self> {
        match key {
            ComponentKey::Rust(type_id) => {
                let reg = registration_for(type_id)?;
                (reg.traced)()
                    .can_name_an_entity()
                    .then_some(Self::Rust(reg))
            }
            ComponentKey::Declared(_) => {
                let fields = vtable.columns.packed()?.fields();
                let names = |kind| matches!(kind, FieldKind::Entity | FieldKind::Value);
                let mut kinds = fields.iter().map(|field| field.kind);
                kinds.any(names).then_some(Self::Declared(vtable))
            }
        }
    }
}
