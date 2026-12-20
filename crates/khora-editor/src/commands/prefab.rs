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

//! Saving an entity as a prefab and spawning one.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::editor_ui::{PrefabApplyScope, PropertyEdit};
use khora_sdk::khora_core::asset::{kinds, AssetUUID};
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::khora_data::ecs::{PrefabInstance, World};
use khora_sdk::khora_data::scene::record::ReportEntry;
use khora_sdk::khora_data::scene::{
    apply_to_prefab_reporting, instance_of, instantiate_prefab, prefab_world,
    serialize_prefab_reporting, write_scene_file, CompactEncoding, InstanceOf, PrefabApply,
    PrefabSource,
};
use khora_sdk::prelude::ecs::*;
use khora_sdk::{EditorState, GameWorld};

use crate::ops::declared::{authored_rows, conformed, field_of, field_overrides, rebound_fields};
use crate::ops::prefab_overrides::{json_overrides, rebound, reverted};

use crate::project_prefabs::ProjectPrefabs;
use crate::project_vfs::{ProjectVfs, WriteSlot};

/// Takes the queued [`EditorRequest::SaveAsPrefabAt`] and [`EditorRequest::SaveAsPrefab`]s,
/// writing each entity's subtree as a `.kprefab`.
///
/// [`EditorRequest::SaveAsPrefabAt`], from a drop on an asset folder,
/// carries its path under `<project>/assets/` and writes at once;
/// [`EditorRequest::SaveAsPrefab`], from the scene tree's "Save as
/// Prefab…", asks for the file first.
pub fn save_queued_prefabs(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    // Drag-drop path: pre-chosen folder, no dialog.
    let at_paths = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SaveAsPrefabAt { entity, path } => Ok((entity, path)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (entity, rel_path) in at_paths {
        let left_out = save_prefab_to_project_path(project_vfs, world, entity, &rel_path);
        report_prefab_save(editor_state, world, left_out);
    }

    // Right-click path: file dialog.
    let entities = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SaveAsPrefab { entity } => Ok(entity),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    if entities.is_empty() {
        return;
    }
    // A prefab is saved in its project: with none open, nothing is asked.
    let Some(assets) = super::saved_in_project::assets_folder(project_vfs) else {
        log::error!(
            "The prefab is not saved: {}",
            super::saved_in_project::no_project(kinds::PREFAB.name())
        );
        return;
    };
    for entity in entities {
        // The file first: the prefab it is decides what may be linked to.
        let Some(path) = pick_prefab_to_save(&assets) else {
            continue;
        };
        let left_out = save_prefab_as(project_vfs, world, entity, &path);
        report_prefab_save(editor_state, world, left_out);
    }
}

/// Returns the prefab file the user picks to save to, the dialog starting in the project's assets folder `assets`; `None` when cancelled.
fn pick_prefab_to_save(assets: &std::path::Path) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Khora Prefab", &["kprefab"])
        .set_directory(assets)
        .set_file_name("prefab.kprefab")
        .save_file()
}

/// Saves `entity`'s subtree as a `.kprefab` at `path`, a file picked by a Save As, through the open project.
///
/// Refused as a scene's Save As is ([`saved_in_project`]): no project open, a
/// file outside the project's `assets/`, a path there the project refuses, or
/// a file that is no `.kprefab` by its extension, in any case, write nothing,
/// and say why. A name with no extension is the `.kprefab` of that name, as a
/// file dialog adds it. Returns what the file left out; `None` when no prefab
/// reached disk, which reports nothing.
///
/// [`saved_in_project`]: super::saved_in_project::saved_in_project
pub(super) fn save_prefab_as(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    entity: EntityId,
    path: &std::path::Path,
) -> Option<Vec<ReportEntry>> {
    let (_, key) = super::saved_in_project::saved_in_project(project_vfs, path, kinds::PREFAB)?;
    save_prefab_to_project_path(project_vfs, world, entity, &key)
}

/// Saves `entity`'s subtree as the `.kprefab` at `rel_path` under the project's `assets/`.
///
/// Returns what the file left out; `None` when no prefab reached disk.
fn save_prefab_to_project_path(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    entity: EntityId,
    rel_path: &str,
) -> Option<Vec<ReportEntry>> {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Prefab drop ignored: no project is open");
        return None;
    };
    let slot = match pvfs_arc.lock() {
        Ok(mut pvfs) => reserve_prefab(&mut pvfs, rel_path)?,
        Err(_) => {
            log::error!("Project VFS mutex poisoned");
            return None;
        }
    };
    save_prefab_in_slot(pvfs_arc, world, entity, slot)
}

/// Reserves the write of a prefab at `rel_fwd` under the project's `assets/`; `None`, logged, when refused.
fn reserve_prefab(pvfs: &mut ProjectVfs, rel_fwd: &str) -> Option<WriteSlot> {
    match pvfs.reserve_write(rel_fwd) {
        Ok(slot) => Some(slot),
        Err(e) => {
            log::error!("Failed to save prefab '{rel_fwd}': {e:#}");
            None
        }
    }
}

/// Saves `entity`'s subtree as the prefab `slot` reserved, named by the slot's id.
///
/// An instance of that prefab inside the subtree is written whole. Returns
/// what the file left out; `None` when no prefab reached disk.
fn save_prefab_in_slot(
    pvfs_arc: &Arc<Mutex<ProjectVfs>>,
    world: &GameWorld,
    entity: EntityId,
    slot: WriteSlot,
) -> Option<Vec<ReportEntry>> {
    // Serialized with the project unlocked: it reads the project's prefabs.
    let saved = serialize_prefab_reporting(
        world.inner_world(),
        entity,
        slot.id(),
        &ProjectPrefabs(pvfs_arc),
    );
    let (bytes, left_out) = match saved {
        Ok(saved) => saved,
        Err(e) => {
            log::error!("Failed to serialize prefab subtree: {:?}", e);
            return None;
        }
    };
    let Ok(mut pvfs) = pvfs_arc.lock() else {
        log::error!("Project VFS mutex poisoned");
        return None;
    };
    write_prefab_through_vfs(&mut pvfs, slot, &bytes).then_some(left_out)
}

/// Writes the prefab `bytes` to the file `slot` reserved, through the project, then reindexes.
///
/// Returns whether the file was written.
fn write_prefab_through_vfs(pvfs: &mut ProjectVfs, slot: WriteSlot, bytes: &[u8]) -> bool {
    let rel_fwd = slot.rel().to_owned();
    if let Err(e) = pvfs.write_reserved(slot, bytes) {
        log::error!("Failed to write prefab '{}': {:#}", rel_fwd, e);
        return false;
    }
    if let Err(e) = pvfs.reindex() {
        log::warn!("Prefab saved but index rebuild failed: {:#}", e);
    }
    log::info!("Prefab saved to '{}' ({} bytes)", rel_fwd, bytes.len());
    true
}

/// Asks to report what a prefab save left out, as the `Save` problems, and
/// logs it; a prefab that did not reach disk reports nothing.
fn report_prefab_save(
    editor_state: &Arc<Mutex<EditorState>>,
    world: &GameWorld,
    left_out: Option<Vec<ReportEntry>>,
) {
    let Some(left_out) = left_out else {
        return;
    };
    for entry in &left_out {
        log::warn!("prefab save: {entry}");
    }
    if let Ok(mut state) = editor_state.lock() {
        super::scene::report_save(&mut state, world, &left_out);
    }
}

/// Takes the queued [`EditorRequest::SpawnPrefab`]s: spawns each prefab as a linked instance.
///
/// The id is a `.kprefab`, a glTF scene or another sub-asset prefab, read
/// through the project's VFS; given a parent, the new root is placed under it.
pub fn spawn_queued_prefabs(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &mut GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    let spawns = editor_state
        .lock()
        .map(|mut s| {
            s.take_requests(|request| match request {
                EditorRequest::SpawnPrefab { prefab, parent } => Ok((prefab, parent)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (prefab, parent) in spawns {
        spawn_prefab(project_vfs, world, prefab, parent);
    }
}

/// Spawns `prefab` as a linked instance, its root under `parent` when given.
pub(crate) fn spawn_prefab(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &mut GameWorld,
    prefab: AssetUUID,
    parent: Option<EntityId>,
) {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Prefab spawn requested ({prefab}) but no project is open");
        return;
    };

    // Linked: the instance follows its prefab where it was not overridden.
    match instantiate_prefab(world.inner_world_mut(), prefab, &ProjectPrefabs(pvfs_arc)) {
        Ok(new_root) => {
            // Parent under the hierarchy row it was dropped on, if any.
            if let Some(parent) = parent {
                world.set_parent(new_root, Some(parent));
            }
            log::info!(
                "Prefab {prefab} instantiated (root entity index={}{})",
                new_root.index,
                if parent.is_some() { ", parented" } else { "" }
            );
        }
        Err(e) => log::error!("Failed to instantiate prefab {prefab}: {e:?}"),
    }
}

/// Takes the queued [`EditorRequest::ApplyToPrefab`]s: writes what is applied of each instance into its prefab.
///
/// The prefab's file is rewritten through the project's VFS and reindexed;
/// the other instances in this world follow at once. See the book:
/// concepts/prefabs.md, "Seeing and editing overrides".
pub fn apply_queued_instances(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
) {
    let requests = editor_state
        .lock()
        .map(|mut state| {
            state.take_requests(|request| match request {
                EditorRequest::ApplyToPrefab { entity, scope } => Ok((entity, scope)),
                other => Err(other),
            })
        })
        .unwrap_or_default();
    for (entity, scope) in requests {
        apply_one_to_prefab(project_vfs, world, editor_state, entity, scope);
    }
}

/// Writes what `scope` applies of `entity`'s instance into its prefab.
fn apply_one_to_prefab(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &GameWorld,
    editor_state: &Arc<Mutex<EditorState>>,
    entity: EntityId,
    scope: PrefabApplyScope,
) {
    let Some(pvfs_arc) = project_vfs else {
        log::warn!("Apply to prefab ignored: no project is open");
        return;
    };
    let prefabs = ProjectPrefabs(pvfs_arc);
    let inner = world.inner_world();
    let Some(instance) = instance_of(inner, entity, &prefabs) else {
        log::warn!("Apply to prefab ignored: the entity is no part of a prefab instance");
        return;
    };
    // An imported file (a glTF scene) is never written: the instance keeps
    // its changes.
    let read_only = pvfs_arc
        .lock()
        .map(|vfs| vfs.is_part_of_a_file(instance.prefab))
        .unwrap_or(true);
    if read_only {
        log::warn!(
            "Apply to prefab ignored: {} is imported from another file and takes no changes; \
             they stay on the instance",
            instance.prefab
        );
        return;
    }
    let what = match scope {
        PrefabApplyScope::Field { type_name, path } => PrefabApply::Field {
            entity,
            component: type_name,
            path,
        },
        PrefabApplyScope::Component { type_name } => PrefabApply::Component {
            entity,
            component: type_name,
        },
        PrefabApplyScope::Instance => PrefabApply::Instance,
    };
    let (record, left_out) = match apply_to_prefab_reporting(inner, &instance, &what, &prefabs) {
        Ok(applied) => applied,
        Err(e) => {
            log::error!("Failed to apply to the prefab: {e}");
            return;
        }
    };
    let bytes = match write_scene_file(&record, &CompactEncoding) {
        Ok(file) => file.to_bytes(),
        Err(e) => {
            log::error!("Failed to write the prefab: {e}");
            return;
        }
    };

    // The other instances follow the new prefab now, not on their next load:
    // a save in between would pin the old value as an override.
    let others = other_instances(inner, &instance);
    let before: Vec<_> = others
        .iter()
        .filter_map(|other| {
            prefab_world(inner, other, &prefabs)
                .ok()
                .map(|w| (*other, w))
        })
        .collect();

    let rel = match pvfs_arc.lock() {
        Ok(pvfs) => pvfs.rel_path_of(instance.prefab),
        Err(_) => {
            log::error!("Project VFS mutex poisoned");
            return;
        }
    };
    let Some(rel) = rel else {
        log::error!("Apply to prefab: the prefab's file is not in the project index");
        return;
    };
    let written = pvfs_arc.lock().is_ok_and(|mut pvfs| {
        reserve_prefab(&mut pvfs, &rel)
            .is_some_and(|slot| write_prefab_through_vfs(&mut pvfs, slot, &bytes))
    });
    // What the prefab could not take is the apply's report, as a save's.
    report_prefab_save(editor_state, world, written.then_some(left_out));

    let edits = rebased_instances(inner, &before, &prefabs);
    if let Ok(mut state) = editor_state.lock() {
        for edit in edits {
            state.push_edit(edit);
        }
    }
}

/// Returns every instance of `instance`'s prefab in `world` but `instance`
/// itself.
fn other_instances(world: &World, instance: &InstanceOf) -> Vec<InstanceOf> {
    world
        .query::<(EntityId, &PrefabInstance)>()
        .filter(|(root, link)| *root != instance.root && link.prefab == instance.prefab)
        .map(|(root, link)| InstanceOf {
            root,
            prefab: link.prefab,
        })
        .collect()
}

/// Returns the edits that carry each instance in `before` onto its prefab as it now is.
///
/// A value the instance overrides stays the instance's; any other takes the prefab's new one.
fn rebased_instances(
    world: &World,
    before: &[(InstanceOf, World)],
    prefabs: &dyn PrefabSource,
) -> Vec<PropertyEdit> {
    let mut edits = Vec::new();
    for (instance, old) in before {
        let Ok(new) = prefab_world(world, instance, prefabs) else {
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
                if !reg.is_saved() || reg.type_name == "PrefabInstance" {
                    continue;
                }
                let type_name = reg.type_name.to_owned();
                let live = (reg.to_json)(world, member);
                let was = (reg.to_json)(old, twin).map(|value| rebound(&value, old, world));
                let is = (reg.to_json)(&new, now).map(|value| rebound(&value, &new, world));
                match (live, was, is) {
                    // The new prefab value, with the instance's own overrides
                    // put back on top.
                    (Some(live), Some(was), Some(is)) => {
                        let rebased = json_overrides(&live, &was)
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
                    // The prefab gained it: the instance, which had it not,
                    // gains it too.
                    (None, None, Some(is)) => edits.push(PropertyEdit::InsertComponentJson {
                        entity: member,
                        type_name,
                        value: is,
                    }),
                    // The prefab lost it: the instance loses it too, unless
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

/// Does [`rebased_instances`] for the declared components of one member.
///
/// `twin` in the prefab's `old` expansion, `now` in its `new` one. A field the
/// member set apart from the old prefab keeps its value; every other takes the new one.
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
