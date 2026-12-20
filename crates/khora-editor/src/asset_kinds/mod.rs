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

//! What the editor does with an asset of each kind: what opening it does,
//! what a drop into the scene makes, what a drop on an entity gives it.

mod asset_kind_editor;
mod assign;
mod attach;
mod builtin;
mod open;
mod place;
mod placement;

pub(crate) use asset_kind_editor::AssetKindEditor;
pub(crate) use assign::Assign;
pub(crate) use attach::{attach, spawn};
pub(crate) use open::Open;
pub(crate) use place::Place;
pub(crate) use placement::Placement;

use khora_sdk::khora_core::asset::AssetKind;
use khora_sdk::khora_data::ecs::component_of;

/// Returns what the editor does with an asset of `kind`.
///
/// A kind with no [`AssetKindEditor`] opens externally, and is placed and
/// assigned through its reference component when it has one
/// (`khora_data::ecs::component_of`); with none, it is neither.
pub(crate) fn editor_for(kind: AssetKind) -> AssetKindEditor {
    if let Some(editor) = inventory::iter::<AssetKindEditor>
        .into_iter()
        .find(|editor| editor.kind == kind)
    {
        return *editor;
    }
    let referenced = component_of(kind).is_some();
    AssetKindEditor {
        kind,
        open: Open::External,
        place: referenced.then_some(Place::Spawn),
        assign: referenced.then_some(Assign::Attach),
    }
}

#[cfg(test)]
mod tests;
