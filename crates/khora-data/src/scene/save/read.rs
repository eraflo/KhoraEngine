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

//! A record as this build reads it: today's names, values at today's types.

use std::collections::HashSet;

use khora_core::ecs::PersistentId;

use crate::ecs::World;
use crate::scene::apply::{prepare_given, readings, Identity, LoadFailure};
use crate::scene::capture::capture_keeping_session_values;
use crate::scene::component_registration::Kept;
use crate::scene::declared::{described, register_all, DeclaredRecord};
use crate::scene::declared_cells::{put_back, set_apart};
use crate::scene::record::LoadReport;
use crate::scene::scene_record::SceneRecord;
use crate::scene::session_only_read::SessionOnlyRead;
use crate::scene::ties::Ties;

/// Returns `record` as this build reads it, and what the reading adapted.
///
/// A normalisation, never a change of content: a value only the session holds
/// is kept, so comparing and composing see it as written.
///
/// Components and fields come back by today's names, values at today's type.
/// `entities` lists every entity the values may refer to, so a reference to one
/// without a row stays a reference. A script-declared component is read under
/// its declaration in `under` when there is one, else under the record's own.
///
/// # Errors
/// The record cannot be loaded or captured again.
pub(in crate::scene) fn as_read(
    record: &SceneRecord,
    entities: Vec<PersistentId>,
    kept: Kept,
    under: &[DeclaredRecord],
) -> Result<(SceneRecord, LoadReport), LoadFailure> {
    let whole = SceneRecord {
        entities,
        imprints: Vec::new(),
        pages: record.pages.clone(),
        declared: record.declared.clone(),
    };
    let (world, report) = read_into_a_world(&whole, kept, under)?;
    let captured = capture_keeping_session_values(&world, kept);
    captured
        .map(|record| (record, report))
        .map_err(|error| LoadFailure {
            message: error.to_string(),
            report: Default::default(),
        })
}

/// Returns a scratch world holding `scene`, its imprints expanded, as this build reads it.
///
/// Its declared components are read under `under`.
pub(in crate::scene) fn scene_as_world(
    scene: &SceneRecord,
    under: &[DeclaredRecord],
) -> Result<World, LoadFailure> {
    let (world, _) = read_into_a_world(scene, Kept::Scene, under)?;
    Ok(world)
}

/// Returns a scratch world holding `record`, and what the reading adapted.
fn read_into_a_world(
    record: &SceneRecord,
    kept: Kept,
    under: &[DeclaredRecord],
) -> Result<(World, LoadReport), LoadFailure> {
    let mut world = World::new();
    register_all(&mut world, under);
    // Read to be compared and composed, not loaded: a value only the session
    // holds is kept on both ends, and refused only by the load that lands.
    let (catalog, hold) = readings(&mut world, record.entities.len());
    let report = prepare_given(
        &catalog,
        hold,
        record,
        kept,
        Ties::default(),
        SessionOnlyRead::Kept,
    )?
    .commit(&mut world, Identity::Keep)
    .report;
    Ok((world, report))
}

/// Does [`as_read`], but for the components a script declares, which keep every field and
/// each value's own type.
///
/// They are those `record` or `under` declares.
///
/// # Errors
/// As [`as_read`].
pub(in crate::scene) fn as_held(
    record: &SceneRecord,
    entities: Vec<PersistentId>,
    kept: Kept,
    under: &[DeclaredRecord],
) -> Result<(SceneRecord, LoadReport), LoadFailure> {
    let among: HashSet<PersistentId> = entities.iter().copied().collect();
    let Some(apart) = set_apart(record, &among, kept, under) else {
        return as_read(record, entities, kept, under);
    };
    let (read, mut report) = as_read(&apart.rest, entities, kept, &[])?;
    report.entries.extend(apart.report);
    let entities = read.entities.clone();
    let pages = put_back(read, apart.cells);
    let held = SceneRecord {
        declared: described(&pages, under.iter().chain(&record.declared)),
        entities,
        pages,
        imprints: Vec::new(),
    };
    Ok((held, report))
}

/// Returns `scene` as this build reads it, its declared components under `under`.
pub(crate) fn scene_as_read(
    scene: &SceneRecord,
    under: &[DeclaredRecord],
) -> Result<(SceneRecord, LoadReport), LoadFailure> {
    as_read(scene, scene.entities.clone(), Kept::Scene, under)
}
