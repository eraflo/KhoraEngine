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

//! The components of one entity, told apart by domain: the columns and the markers of its rows.

use crate::ecs::{ComponentKey, ComponentRegistry, SemanticDomain};

/// The components of one entity, by the domain each has its row in.
#[derive(Default)]
pub(crate) struct SplitSignature {
    /// The signature of the page of each domain, by [`SemanticDomain::index`].
    pub(crate) columns: [Vec<ComponentKey>; SemanticDomain::COUNT],
    /// The markers held in each domain.
    pub(crate) markers: [Vec<ComponentKey>; SemanticDomain::COUNT],
    named: [bool; SemanticDomain::COUNT],
}

impl SplitSignature {
    /// Splits `keys`, sorted and each there once; `None` when `registry` does not know one.
    pub(crate) fn of(
        registry: &ComponentRegistry,
        keys: impl IntoIterator<Item = ComponentKey>,
    ) -> Option<Self> {
        let mut split = Self::default();
        for key in keys {
            let vtable = registry.vtable(key)?;
            let domain = vtable.domain.index();
            split.named[domain] = true;
            let kept = if vtable.marker {
                &mut split.markers
            } else {
                &mut split.columns
            };
            kept[domain].push(key);
        }
        Some(split)
    }

    /// Returns the domains the entity has a row in.
    pub(crate) fn domains(&self) -> impl Iterator<Item = SemanticDomain> + use<> {
        let named = self.named;
        SemanticDomain::ALL
            .into_iter()
            .filter(move |domain| named[domain.index()])
    }
}
