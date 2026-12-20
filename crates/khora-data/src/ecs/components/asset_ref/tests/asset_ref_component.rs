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

//! The component that references a kind's assets, found by the kind.

use std::any::TypeId;

use khora_core::asset::{kinds, Material};

use crate::ecs::{component_of, AssetRef};
use crate::scene::ComponentRegistration;

/// The name the component of type `T` is registered under.
fn registered_name<T: 'static>() -> &'static str {
    inventory::iter::<ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_id == TypeId::of::<T>())
        .map(|registration| registration.type_name)
        .unwrap_or_else(|| panic!("`{}` is not registered", std::any::type_name::<T>()))
}

/// **A kind whose reference is a component names it**: the mesh's is
/// `AssetRef<Mesh>`, the material's the name its reference is registered
/// under; a sound, which no component references, names none.
#[test]
fn component_of_names_the_reference_component() {
    assert_eq!(component_of(kinds::MESH), Some("AssetRef<Mesh>"));
    assert_eq!(
        component_of(kinds::MATERIAL),
        Some(registered_name::<AssetRef<Box<dyn Material>>>())
    );
    assert_eq!(component_of(kinds::SOUND), None);
}
