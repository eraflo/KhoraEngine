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

//! How the values a reconciliation brings are read into the components of a world.

use std::collections::HashMap;
use std::sync::Arc;

use super::super::apply::{plan_declared, to_register, LoadFailure};
use super::super::component_registration::{registration_of, StagedComponent};
use super::super::declared::DeclaredLoad;
use super::super::load_catalog::LoadCatalog;
use super::super::record::{LoadReport, Record, ReferenceReader};
use super::super::scene_record::SceneRecord;
use super::refused;
use crate::ecs::{ComponentKey, RuntimeComponentDecl, World};

/// The components of one world, as they were when a record was read for it.
#[derive(Debug, Clone)]
pub(super) struct Readers {
    /// How each declared component of the record is read.
    loads: HashMap<String, Arc<DeclaredLoad>>,
    /// The declarations the world did not have.
    register: Vec<RuntimeComponentDecl>,
    /// The generation of the world's components.
    generation: u64,
}

impl Readers {
    /// Returns how the components of `record` that `used` names are read as `catalog` has them.
    ///
    /// # Errors
    /// A component is neither known, declared nor retired.
    pub(super) fn of<'n>(
        catalog: &LoadCatalog,
        record: &SceneRecord,
        used: impl Iterator<Item = &'n str>,
    ) -> Result<Self, LoadFailure> {
        let loads = plan_declared(catalog, record, &LoadReport::default())?;
        Ok(Self {
            register: to_register(&loads, used),
            loads,
            generation: catalog.generation(),
        })
    }

    /// Returns whether the components of `world` are as they were.
    pub(super) fn stand_in(&self, world: &World) -> bool {
        self.generation == world.components().generation()
    }

    /// Registers in `world` the declared components it lacks.
    pub(super) fn register(&self, world: &mut World) {
        for declaration in &self.register {
            if world.components().key_named(&declaration.name).is_some() {
                continue;
            }
            if let Err(error) = world.register_runtime_component(declaration.clone()) {
                log::error!("`{}` could not be registered: {error}", declaration.name);
            }
        }
    }

    /// Reads one value of the component `name`, and returns the component's key with it.
    pub(super) fn staged(
        &self,
        name: &str,
        value: &Record,
        references: &mut dyn ReferenceReader,
    ) -> Result<(ComponentKey, StagedComponent), LoadFailure> {
        let unread = |error| refused(format!("`{name}` cannot be read: {error}"));
        if let Some(registration) = registration_of(name) {
            return (registration.stage)(value, references)
                .map(|staged| (ComponentKey::Rust(registration.type_id), staged))
                .map_err(unread);
        }
        let load = self
            .loads
            .get(name)
            .ok_or_else(|| refused(format!("nothing declares the component `{name}`")))?;
        load.stage_record(value, references)
            .map(|staged| (load.key, staged))
            .map_err(unread)
    }
}
