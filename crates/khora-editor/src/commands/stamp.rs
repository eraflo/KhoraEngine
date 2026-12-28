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

//! Saving an entity as a stamp and spawning one.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::editor_ui::{PropertyEdit, StampApplyScope};
use khora_sdk::khora_core::asset::{kinds, AssetUUID};
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::khora_data::ecs::{Imprint, World};
use khora_sdk::khora_data::scene::record::ReportEntry;
use khora_sdk::khora_data::scene::{
    apply_to_stamp_reporting, imprint_of, lay_stamp, serialize_stamp_reporting, stamp_world,
    write_scene_file, CompactEncoding, ImprintOf, StampApply, StampSource,
};
use khora_sdk::prelude::ecs::*;
use khora_sdk::{EditorState, GameWorld};

use crate::ops::declared::{authored_rows, conformed, field_of, field_overrides, rebound_fields};
use crate::ops::stamp_overrides::{json_overrides, overridden, rebound, reverted};

use crate::project_stamps::ProjectStamps;
use crate::project_vfs::{ProjectVfs, WriteSlot};

/// Takes the queued [`EditorRequest::SaveAsStampAt`] and [`EditorRequest::SaveAsStamp`]s,
/// writing each entity's subtree as a `.kstamp`.
///
/// [`EditorRequest::SaveAsStampAt`], from a drop on an asset folder,
/// carries its path under `<project>/assets/` and writes at once;
/// [`EditorRequest::SaveAsStamp`], from the scene tree's "Save as
/// Stamp…", asks for the file first.
pub fn save_queued_stamps(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    // Drag-drop path: pre-chosen folder, no dialog.
    let at_paths = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SaveAsStampAt { entity, path } => Ok((entity, path)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (entity, rel_path) in at_paths {
        let left_out = save_stamp_to_project_path(project_vfs, world, entity, &rel_path);
        report_stamp_save(editor_state, world, left_out);
    }

    // Right-click path: file dialog.
    let entities = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SaveAsStamp { entity } => Ok(entity),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    if entities.is_empty() {
        return;
    }
    // A stamp is saved in its project: with none open, nothing is asked.
    let Some(assets) = super::saved_in_project::assets_folder(project_vfs) else {
        log::error!(
            "The stamp is not saved: {}",
            super::saved_in_project::no_project(kinds::STAMP.name())
        );
        return;
    };
    for entity in entities {
        // The file first: the stamp it is decides what may be linked to.
        let Some(path) = pick_stamp_to_save(&assets) else {
            continue;
        };
        let left_out = save_stamp_as(project_vfs, world, entity, &path);
        report_stamp_save(editor_state, world, left_out);
    }
}

/// Returns the stamp file the user picks to save to, the dialog starting in the project's assets folder `assets`; `None` when cancelled.
fn pick_stamp_to_save(assets: &std::path::Path) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Khora Stamp", &["kstamp"])
        .set_directory(assets)
        .set_file_name("stamp.kstamp")
        .save_file()
}

/// Saves `entity`'s subtree as a `.kstamp` at `path`, a file picked by a Save As, through the open project.
///
/// Refused as a scene's Save As is ([`saved_in_project`]): no project open, a
/// file outside the project's `assets/`, a path there the project refuses, or
/// a file that is no `.kstamp` by its extension, in any case, write nothing,
/// and say why. A name with no extension is the `.kstamp` of that name, as a
/// file dialog adds it. Returns what the file left out; `None` when no stamp
/// reached disk, which reports nothing.
///
/// [`saved_in_project`]: super::saved_in_project::saved_in_project
pub(super) fn save_stamp_as(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    entity: EntityId,
    path: &std::path::Path,
) -> Option<Vec<ReportEntry>> {
    let (_, key) = super::saved_in_project::saved_in_project(project_vfs, path, kinds::STAMP)?;
    save_stamp_to_project_path(project_vfs, world, entity, &key)
}

/// Saves `entity`'s subtree as the `.kstamp` at `rel_path` under the project's `assets/`.
///
/// Returns what the file left out; `None` when no stamp reached disk.
fn save_stamp_to_project_path(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    entity: EntityId,
    rel_path: &str,
) -> Option<Vec<ReportEntry>> {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Stamp drop ignored: no project is open");
        return None;
    };
    let slot = match pvfs_arc.lock() {
        Ok(mut pvfs) => reserve_stamp(&mut pvfs, rel_path)?,
        Err(_) => {
            log::error!("Project VFS mutex poisoned");
            return None;
        }
    };
    save_stamp_in_slot(pvfs_arc, world, entity, slot)
}

/// Reserves the write of a stamp at `rel_fwd` under the project's `assets/`; `None`, logged, when refused.
fn reserve_stamp(pvfs: &mut ProjectVfs, rel_fwd: &str) -> Option<WriteSlot> {
    match pvfs.reserve_write(rel_fwd) {
        Ok(slot) => Some(slot),
        Err(e) => {
            log::error!("Failed to save stamp '{rel_fwd}': {e:#}");
            None
        }
    }
}

/// Saves `entity`'s subtree as the stamp `slot` reserved, named by the slot's id.
///
/// An imprint of that stamp inside the subtree is written whole. Returns
/// what the file left out; `None` when no stamp reached disk.
fn save_stamp_in_slot(
    pvfs_arc: &Arc<Mutex<ProjectVfs>>,
    world: &GameWorld,
    entity: EntityId,
    slot: WriteSlot,
) -> Option<Vec<ReportEntry>> {
    // Serialized with the project unlocked: it reads the project's stamps.
    let saved = serialize_stamp_reporting(
        world.inner_world(),
        entity,
        slot.id(),
        &ProjectStamps(pvfs_arc),
    );
    let (bytes, left_out) = match saved {
        Ok(saved) => saved,
        Err(e) => {
            log::error!("Failed to serialize stamp subtree: {:?}", e);
            return None;
        }
    };
    let Ok(mut pvfs) = pvfs_arc.lock() else {
        log::error!("Project VFS mutex poisoned");
        return None;
    };
    write_stamp_through_vfs(&mut pvfs, slot, &bytes).then_some(left_out)
}

/// Writes the stamp `bytes` to the file `slot` reserved, through the project, then reindexes.
///
/// Returns whether the file was written.
fn write_stamp_through_vfs(pvfs: &mut ProjectVfs, slot: WriteSlot, bytes: &[u8]) -> bool {
    let rel_fwd = slot.rel().to_owned();
    if let Err(e) = pvfs.write_reserved(slot, bytes) {
        log::error!("Failed to write stamp '{}': {:#}", rel_fwd, e);
        return false;
    }
    if let Err(e) = pvfs.reindex() {
        log::warn!("Stamp saved but index rebuild failed: {:#}", e);
    }
    log::info!("Stamp saved to '{}' ({} bytes)", rel_fwd, bytes.len());
    true
}

/// Asks to report what a stamp save left out, as the `Save` problems, and
/// logs it; a stamp that did not reach disk reports nothing.
fn report_stamp_save(
    editor_state: &Arc<Mutex<EditorState>>,
    world: &GameWorld,
    left_out: Option<Vec<ReportEntry>>,
) {
    let Some(left_out) = left_out else {
        return;
    };
    for entry in &left_out {
        log::warn!("stamp save: {entry}");
    }
    if let Ok(mut state) = editor_state.lock() {
        super::scene::report_save(&mut state, world, &left_out);
    }
}

/// Takes the queued [`EditorRequest::SpawnStamp`]s: spawns each stamp as a linked imprint.
///
/// The id is a `.kstamp`, a glTF scene or another sub-asset stamp, read
/// through the project's VFS; given a parent, the new root is placed under it.
pub fn spawn_queued_stamps(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &mut GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    let spawns = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SpawnStamp { stamp, parent } => Ok((stamp, parent)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (stamp, parent) in spawns {
        spawn_stamp(project_vfs, world, stamp, parent);
    }
}

/// Spawns `stamp` as a linked imprint, its root under `parent` when given.
pub(crate) fn spawn_stamp(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &mut GameWorld,
    stamp: AssetUUID,
    parent: Option<EntityId>,
) {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Stamp spawn requested ({stamp}) but no project is open");
        return;
    };

    // Linked: the imprint follows its stamp where it was not overridden.
    match lay_stamp(world.inner_world_mut(), stamp, &ProjectStamps(pvfs_arc)) {
        Ok(new_root) => {
            // Parent under the hierarchy row it was dropped on, if any.
            if let Some(parent) = parent {
                world.set_parent(new_root, Some(parent));
            }
            log::info!(
                "Stamp {stamp} instantiated (root entity index={}{})",
                new_root.index,
                if parent.is_some() { ", parented" } else { "" }
            );
        }
        Err(e) => log::error!("Failed to instantiate stamp {stamp}: {e:?}"),
    }
}

/// Takes the queued [`EditorRequest::ApplyToStamp`]s: writes what is applied of each imprint into its stamp.
///
/// The stamp's file is rewritten through the project's VFS and reindexed;
/// the other imprints in this world follow at once. See the book:
/// concepts/stamps.md, "Seeing and editing overrides".
pub fn apply_queued_imprints(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    let requests = editor_state
        .lock()
        .map(|mut state| {
            state.take_requests(|request| match request {
                EditorRequest::ApplyToStamp { entity, scope } => Ok((entity, scope)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (entity, scope) in requests {
        apply_one_to_stamp(project_vfs, world, editor_state, entity, scope);
    }
}

/// Writes what `scope` applies of `entity`'s imprint into its stamp.
fn apply_one_to_stamp(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
    entity: EntityId,
    scope: StampApplyScope,
) {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Apply to stamp ignored: no project is open");
        return;
    };
    let stamps = ProjectStamps(pvfs_arc);
    let inner = world.inner_world();
    let Some(imprint) = imprint_of(inner, entity, &stamps) else {
        log::warn!("Apply to stamp ignored: the entity is no part of an imprint");
        return;
    };
    // An imported file (a glTF scene) is never written: the imprint keeps
    // its changes.
    let read_only = pvfs_arc
        .lock()
        .map(|vfs| vfs.is_part_of_a_file(imprint.stamp))
        .unwrap_or(true);
    if read_only {
        log::warn!(
            "Apply to stamp ignored: {} is imported from another file and takes no changes; \
             they stay on the imprint",
            imprint.stamp
        );
        return;
    }
    let what = match scope {
        StampApplyScope::Field { type_name, path } => StampApply::Field {
            entity,
            component: type_name,
            path,
        },
        StampApplyScope::Component { type_name } => StampApply::Component {
            entity,
            component: type_name,
        },
        StampApplyScope::Imprint => StampApply::Imprint,
    };
    let (record, left_out) = match apply_to_stamp_reporting(inner, &imprint, &what, &stamps) {
        Ok(applied) => applied,
        Err(e) => {
            log::error!("Failed to apply to the stamp: {e}");
            return;
        }
    };
    let bytes = match write_scene_file(&record, &CompactEncoding) {
        Ok(file) => file.to_bytes(),
        Err(e) => {
            log::error!("Failed to write the stamp: {e}");
            return;
        }
    };

    // The other imprints follow the new stamp now, not on their next load:
    // a save in between would pin the old value as an override.
    let others = other_imprints(inner, &imprint);
    let before: Vec<_> = others
        .iter()
        .filter_map(|other| stamp_world(inner, other, &stamps).ok().map(|w| (*other, w)))
        .collect();

    let rel = match pvfs_arc.lock() {
        Ok(pvfs) => pvfs.rel_path_of(imprint.stamp),
        Err(_) => {
            log::error!("Project VFS mutex poisoned");
            return;
        }
    };
    let Some(rel) = rel else {
        log::error!("Apply to stamp: the stamp's file is not in the project index");
        return;
    };
    let written = pvfs_arc.lock().is_ok_and(|mut pvfs| {
        reserve_stamp(&mut pvfs, &rel)
            .is_some_and(|slot| write_stamp_through_vfs(&mut pvfs, slot, &bytes))
    });
    // What the stamp could not take is the apply's report, as a save's.
    report_stamp_save(editor_state, world, written.then_some(left_out));

    let edits = rebased_imprints(inner, &before, &stamps);
    if let Ok(mut state) = editor_state.lock() {
        for edit in edits {
            state.push_edit(edit);
        }
    }
}

/// Returns every imprint of `imprint`'s stamp in `world` but `imprint`
/// itself.
fn other_imprints(world: &World, imprint: &ImprintOf) -> Vec<ImprintOf> {
    world
        .query::<(EntityId, &Imprint)>()
        .filter(|(root, link)| *root != imprint.root && link.stamp == imprint.stamp)
        .map(|(root, link)| ImprintOf {
            root,
            stamp: link.stamp,
        })
        .collect()
}

/// Returns the edits that carry each imprint in `before` onto its stamp as it now is.
///
/// A value the imprint overrides stays the imprint's; any other takes the stamp's new one.
fn rebased_imprints(
    world: &World,
    before: &[(ImprintOf, World)],
    stamps: &dyn StampSource,
) -> Vec<PropertyEdit> {
    let mut edits = Vec::new();
    for (imprint, old) in before {
        let Ok(new) = stamp_world(world, imprint, stamps) else {
            continue;
        };
        for twin in old.iter_entities() {
            let Some(id) = old.persistent_id(twin) else {
                continue;
            };
            let (Some(member), Some(now)) = (world.entity_with_id(id), new.entity_with_id(id))
            else {
                continue;
            };
            for reg in inventory::iter::<khora_sdk::ComponentRegistration> {
                if !reg.is_saved() || reg.type_name == "Imprint" {
                    continue;
                }
                let type_name = reg.type_name.to_owned();
                let live = (reg.to_json)(world, member);
                let was = (reg.to_json)(old, twin).map(|value| rebound(&value, old, world));
                let is = (reg.to_json)(&new, now).map(|value| rebound(&value, &new, world));
                match (live, was, is) {
                    // The new stamp value, with the imprint's own overrides
                    // put back on top.
                    (Some(live), Some(was), Some(is)) => {
                        let rebased = overridden(reg, world, member, &live, &was)
                            .iter()
                            .fold(is, |value, path| reverted(&value, &live, path));
                        if rebased != live {
                            edits.push(PropertyEdit::SetComponentJson {
                                entity: member,
                                type_name,
                                value: rebased,
                            });
                        }
                    }
                    // The stamp gained it: the imprint, which had it not,
                    // gains it too.
                    (None, None, Some(is)) => edits.push(PropertyEdit::InsertComponentJson {
                        entity: member,
                        type_name,
                        value: is,
                    }),
                    // The stamp lost it: the imprint loses it too, unless
                    // it had made it its own.
                    (Some(live), Some(was), None) if json_overrides(&live, &was).is_empty() => {
                        edits.push(PropertyEdit::RemoveComponent {
                            entity: member,
                            type_name,
                        })
                    }
                    _ => {}
                }
            }
            edits.extend(rebased_declared(world, member, old, twin, &new, now));
        }
    }
    edits
}

/// Does [`rebased_imprints`] for the declared components of one member.
///
/// `twin` in the stamp's `old` expansion, `now` in its `new` one. A field the
/// member set apart from the old stamp keeps its value; every other takes the new one.
fn rebased_declared(
    world: &World,
    member: EntityId,
    old: &World,
    twin: EntityId,
    new: &World,
    now: EntityId,
) -> Vec<PropertyEdit> {
    let live = authored_rows(world, member);
    let was = authored_rows(old, twin);
    let is = authored_rows(new, now);
    let mut names: Vec<&String> = live.iter().chain(&was).chain(&is).map(|(n, _)| n).collect();
    names.sort();
    names.dedup();
    let row = |rows: &[(String, Vec<(String, ScriptValue)>)], from: &World, name: &str| {
        rows.iter()
            .find(|(known, _)| known == name)
            .map(|(_, fields)| conformed(world, name, rebound_fields(fields, from, world)))
    };
    let mut edits = Vec::new();
    for name in names {
        let set = |field: &str, value: &ScriptValue| PropertyEdit::SetDeclaredField {
            entity: member,
            component: name.clone(),
            field: field.to_owned(),
            value: value.clone(),
        };
        match (
            row(&live, world, name),
            row(&was, old, name),
            row(&is, new, name),
        ) {
            (Some(live), Some(was), Some(is)) => {
                let own = field_overrides(&live, &was);
                for (field, value) in &is {
                    if !own.contains(field) && field_of(&live, field) != Some(value) {
                        edits.push(set(field, value));
                    }
                }
            }
            (None, None, Some(is)) => {
                edits.push(PropertyEdit::AddDeclared {
                    entity: member,
                    component: name.clone(),
                });
                edits.extend(is.iter().map(|(field, value)| set(field, value)));
            }
            (Some(live), Some(was), None) if field_overrides(&live, &was).is_empty() => {
                edits.push(PropertyEdit::RemoveDeclared {
                    entity: member,
                    component: name.clone(),
                })
            }
            _ => {}
        }
    }
    edits
}
