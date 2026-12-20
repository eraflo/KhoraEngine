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

//! [`AssetRefComponent`], the component an entity holds to reference an asset of a kind.

use khora_core::asset::{Asset, AssetKind};

/// The component referencing an asset of a kind, submitted by `register_asset_ref!`.
///
/// A kind with one can be given to an entity by name, through the
/// component's registration, with no code of its own.
#[derive(Debug, Clone, Copy)]
pub struct AssetRefComponent {
    /// The kind the component references.
    pub kind: AssetKind,
    /// The component's registered name (`AssetRef<Mesh>`).
    pub component: &'static str,
}

impl AssetRefComponent {
    /// Returns the registration of the component `component`, referencing assets of `A`'s kind.
    pub const fn of<A: Asset>(component: &'static str) -> Self {
        Self {
            kind: A::KIND,
            component,
        }
    }
}

inventory::collect!(AssetRefComponent);

/// Returns the registered name of the component referencing an asset of `kind`, `None` when no reference to it is a component.
pub fn component_of(kind: AssetKind) -> Option<&'static str> {
    inventory::iter::<AssetRefComponent>
        .into_iter()
        .find(|registration| registration.kind == kind)
        .map(|registration| registration.component)
}
