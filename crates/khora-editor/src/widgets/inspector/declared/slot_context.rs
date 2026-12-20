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

//! [`SlotContext`], what an asset slot draws with.

use std::cell::RefCell;

use khora_sdk::editor_ui::{AssetEntry, UiTheme};

use super::asset_slot::SlotMemory;

/// What an asset slot draws with, whether it shows a script's field or a
/// component's.
#[derive(Clone)]
pub(crate) struct SlotContext<'a> {
    /// The inspector theme.
    pub(crate) theme: &'a UiTheme,
    /// The id the slot's own widgets are salted with.
    pub(crate) id: String,
    /// The field's tooltip, said by its label.
    pub(crate) tooltip: Option<&'a str>,
    /// The project's assets, as the asset browser lists them — what the slot
    /// names and offers.
    pub(crate) assets: &'a [AssetEntry],
    /// The epoch `assets` was read at: an asset drag stamped with another one
    /// names an entry of an older list.
    pub(crate) asset_epoch: u64,
    /// Where the slot keeps what outlives the frame — the picker's query, an
    /// asset to reveal. `None`: nothing outlives it.
    pub(crate) memory: Option<&'a RefCell<SlotMemory>>,
}
