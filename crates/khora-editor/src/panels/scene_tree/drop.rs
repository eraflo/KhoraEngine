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

//! Drag and drop onto the tree: entity payloads and dropped assets.

use khora_sdk::editor_ui::*;

use crate::asset_kinds::editor_for;

/// Queues what an asset dropped onto the hierarchy does, as the viewport does.
///
/// A kind that places is placed at the origin, as a tree has no 3D drop
/// point, under the `target` row; one that assigns is given to the `target`
/// row, or else the selection.
pub(super) fn dispatch_asset_drop(
    state: &mut EditorState,
    idx: usize,
    target: Option<khora_sdk::prelude::ecs::EntityId>,
) {
    let Some(entry) = state.asset_entries.get(idx).cloned() else {
        return;
    };
    let editor = editor_for(entry.kind);
    if editor.place.is_some() {
        // Under the row it was dropped on, as Unity and Godot do.
        state.push_request(EditorRequest::PlaceAsset {
            asset: entry.uuid,
            point: [0.0, 0.0, 0.0],
            parent: target,
        });
        let under = if target.is_some() {
            " as child"
        } else {
            " at root"
        };
        log::info!("Hierarchy: '{}' dropped — placing{under}", entry.name);
    } else if editor.assign.is_some() {
        match target.or_else(|| state.selection.iter().copied().next()) {
            Some(entity) => {
                state.push_request(EditorRequest::AssignAsset {
                    asset: entry.uuid,
                    entity,
                });
                log::info!("Hierarchy: '{}' dropped — assigning", entry.name);
            }
            None => log::warn!(
                "Hierarchy: drop '{}' on a row, or select an entity, to assign it",
                entry.name
            ),
        }
    } else {
        log::info!("Hierarchy: a {} is not droppable here", entry.kind);
    }
}
