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

//! Every component whose saved form can name an asset is a holder of asset
//! references, scanned for them: a component registered by hand without its
//! `AssetReferenceRegistration` names assets no scan finds.

use khora_data::assets::{AssetReferenceRegistration, ReferenceScan};
use khora_data::ecs::ComponentKey;

use super::*;

/// The keys of the components that are holders of asset references.
fn holders() -> Vec<ComponentKey> {
    AssetReferenceRegistration::holders()
        .filter_map(|registration| match registration.scan {
            ReferenceScan::Component { key, .. } => Some(key()),
            ReferenceScan::Resource { .. } => None,
        })
        .collect()
}

/// A component whose traced schema names an asset, at any depth, has an
/// `AssetReferenceRegistration`: the engine's and this binary's alike.
#[test]
fn every_component_that_names_assets_is_a_holder() {
    let holders = holders();
    let naming: Vec<&ComponentRegistration> = inventory::iter::<ComponentRegistration>
        .into_iter()
        .filter(|reg| (reg.traced)().names_assets)
        .collect();

    let missing: Vec<&str> = naming
        .iter()
        .filter(|reg| !holders.contains(&ComponentKey::Rust(reg.type_id)))
        .map(|reg| reg.type_name)
        .collect();
    assert!(
        missing.is_empty(),
        "these components name assets but are no holder (registered by hand \
         without an `AssetReferenceRegistration`?): {missing:?}"
    );

    let names: Vec<&str> = naming.iter().map(|reg| reg.type_name).collect();
    for expected in ["AssetRef<Mesh>", "AssetRef<Box<dyn Material>>", "Outfit"] {
        assert!(
            names.contains(&expected),
            "`{expected}` names assets: {names:?}"
        );
    }
    assert!(
        !names.contains(&"Transform"),
        "`Transform` names no asset: {names:?}"
    );
}
