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

//! The registration that declares an asset kind, and the macro that submits it.

use super::AssetKind;
use crate::ui::editor::Icon;

/// One asset kind the engine knows: its name and, if a script can hold one, its Ergon name.
///
/// Submitted by [`register_asset_kind!`](crate::register_asset_kind); two
/// registrations of one name are refused.
#[derive(Debug, Clone, Copy)]
pub struct AssetKindRegistration {
    /// The kind declared.
    pub kind: AssetKind,
    /// The type Ergon spells the kind with: `"Mesh"`; `None` for a kind no script holds.
    pub ergon_name: Option<&'static str>,
    /// The icon a tool shows the kind with; `None` shows a box.
    pub icon: Option<Icon>,
    /// The word a tool lists several of the kind under: `"Meshes"`; `None` lets the tool make one.
    pub plural: Option<&'static str>,
}

inventory::collect!(AssetKindRegistration);

/// Declares an asset kind: a constant naming it and its registration.
///
/// ```ignore
/// khora_core::register_asset_kind!(
///     /// A loot table, `LootTable` in Ergon.
///     pub const LOOT_TABLE = "loot_table", ergon = "LootTable", icon = Package, plural = "Loot tables"
/// );
/// ```
///
/// Every key is optional. Without `ergon = …`, no script can hold the kind;
/// `icon = …` names an [`Icon`] variant; `plural = …` is the word a tool lists
/// several of the kind under.
#[macro_export]
macro_rules! register_asset_kind {
    (@ergon) => {
        ::core::option::Option::None
    };
    (@ergon ergon = $value:literal $(, $($rest:tt)*)?) => {
        ::core::option::Option::Some($value)
    };
    (@ergon $key:ident = $value:tt $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@ergon $($($rest)*)?)
    };
    (@icon) => {
        ::core::option::Option::None
    };
    (@icon icon = $value:ident $(, $($rest:tt)*)?) => {
        ::core::option::Option::Some($crate::ui::editor::Icon::$value)
    };
    (@icon $key:ident = $value:tt $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@icon $($($rest)*)?)
    };
    (@plural) => {
        ::core::option::Option::None
    };
    (@plural plural = $value:literal $(, $($rest:tt)*)?) => {
        ::core::option::Option::Some($value)
    };
    (@plural $key:ident = $value:tt $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@plural $($($rest)*)?)
    };
    // `@check (ergon icon plural)` walks the keys, each flag `[]` until its key
    // is seen, `[x]` after: an unknown key or one given twice fails the build.
    (@check $seen:tt) => {};
    (@check ([x] $icon:tt $plural:tt) ergon = $value:tt $(, $($rest:tt)*)?) => {
        ::core::compile_error!("`register_asset_kind!` takes `ergon` once");
    };
    (@check ($ergon:tt [x] $plural:tt) icon = $value:tt $(, $($rest:tt)*)?) => {
        ::core::compile_error!("`register_asset_kind!` takes `icon` once");
    };
    (@check ($ergon:tt $icon:tt [x]) plural = $value:tt $(, $($rest:tt)*)?) => {
        ::core::compile_error!("`register_asset_kind!` takes `plural` once");
    };
    (@check ([] $icon:tt $plural:tt) ergon = $value:literal $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@check ([x] $icon $plural) $($($rest)*)?);
    };
    (@check ($ergon:tt [] $plural:tt) icon = $value:ident $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@check ($ergon [x] $plural) $($($rest)*)?);
    };
    (@check ($ergon:tt $icon:tt []) plural = $value:literal $(, $($rest:tt)*)?) => {
        $crate::register_asset_kind!(@check ($ergon $icon [x]) $($($rest)*)?);
    };
    (@check $seen:tt $key:ident = $value:tt $(, $($rest:tt)*)?) => {
        ::core::compile_error!(::core::concat!(
            "`register_asset_kind!` takes `ergon = \"…\"`, `icon = Ident` and `plural = \"…\"`, not `",
            ::core::stringify!($key = $value),
            "`"
        ));
    };
    (
        $(#[$meta:meta])*
        $vis:vis const $constant:ident = $name:literal $(, $key:ident = $value:tt)* $(,)?
    ) => {
        $crate::register_asset_kind!(@check ([] [] []) $($key = $value),*);
        $(#[$meta])*
        $vis const $constant: $crate::asset::AssetKind =
            $crate::asset::AssetKind::__declare($name);
        $crate::__inventory::submit! {
            $crate::asset::AssetKindRegistration {
                kind: $constant,
                ergon_name: $crate::register_asset_kind!(@ergon $($key = $value),*),
                icon: $crate::register_asset_kind!(@icon $($key = $value),*),
                plural: $crate::register_asset_kind!(@plural $($key = $value),*),
            }
        }
    };
}
