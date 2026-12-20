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

//! [`AssetSlots`], where a component's card draws an asset slot.
//! See the book: design/editor.md, "Inspector (right, 320 px)".

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_data::scene::record::{ASSET_VARIANT, MADE_VARIANT};
use khora_sdk::khora_data::scene::schema::{AssetPath, AssetStep};
use serde_json::Value;

use super::declared::{Held, SlotContext};

/// Where a component holds asset references, and what their slots draw with.
///
/// The walker matches each row's JSON path against `paths`: a struct field
/// by its name, a list's item by its index, a map's value by any key. An
/// option has no level of its own in the JSON, so its step is passed over.
pub(crate) struct AssetSlots<'a> {
    /// Where the component holds references, as its registration lists them.
    pub(crate) paths: &'a [AssetPath],
    /// What the slots draw with; each salts its widgets by its path.
    pub(crate) cx: SlotContext<'a>,
}

impl AssetSlots<'_> {
    /// Returns the reference held at the JSON path `json`, if one is.
    pub(crate) fn at(&self, json: &[String]) -> Option<&AssetPath> {
        self.paths.iter().find(|path| {
            let steps = json_steps(path);
            steps.len() == json.len() && reaches(&steps, json)
        })
    }

    /// Returns whether a reference sits below `key` of the object at the JSON
    /// path `json`: the object is then a struct, never a one-key enum.
    pub(crate) fn leads_through(&self, json: &[String], key: &str) -> bool {
        self.paths.iter().any(|path| {
            let steps = json_steps(path);
            steps.len() > json.len() && reaches(&steps, json) && matches(steps[json.len()], key)
        })
    }
}

/// Returns the steps of `path` that have a level in the JSON: all but options.
fn json_steps(path: &AssetPath) -> Vec<AssetStep> {
    path.steps
        .iter()
        .copied()
        .filter(|step| *step != AssetStep::Some)
        .collect()
}

/// Returns whether the first steps of `steps` are the keys of `json`.
fn reaches(steps: &[AssetStep], json: &[String]) -> bool {
    steps
        .iter()
        .zip(json)
        .all(|(step, key)| matches(*step, key))
}

/// Returns whether `step` is taken by the JSON key `key`.
fn matches(step: AssetStep, key: &str) -> bool {
    match step {
        AssetStep::Field(name) => name == key,
        AssetStep::Item => key.parse::<usize>().is_ok(),
        AssetStep::Value | AssetStep::Some => true,
    }
}

/// Returns what the reference `value`, in its JSON form, holds; `None` when
/// `value` is not a reference's form.
///
/// `null` is an optional reference set to none; `{"Asset": uuid}` an asset;
/// `{"Made": uuid}` a value made in code; any other one key, the local
/// value of that form.
pub(crate) fn held_of(value: &Value) -> Option<Held<'_>> {
    let form = match value {
        Value::Null => return Some(Held::None),
        Value::Object(form) if form.len() == 1 => form,
        _ => return None,
    };
    let (variant, inner) = form.iter().next()?;
    let uuid = || serde_json::from_value::<AssetUUID>(inner.clone()).ok();
    match variant.as_str() {
        ASSET_VARIANT => uuid().map(Held::Asset),
        MADE_VARIANT => uuid().map(Held::Made),
        local => Some(Held::Local(local)),
    }
}
