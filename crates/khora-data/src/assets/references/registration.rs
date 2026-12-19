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

//! [`AssetReferenceRegistration`], a component or a resource that can hold
//! asset references, and how its references are read.

use khora_core::asset::NamedAsset;
use khora_core::Runtime;

use super::{AssetReferences, ReferenceScan};
use crate::assets::AssetStore;
use crate::ecs::{Component, ComponentKey, Tick, World};

/// Names a component or a resource that can hold asset references.
///
/// `#[derive(Component)]` submits one for every component it saves, and a
/// resource holding references submits its own. Only a holder of references
/// is scanned: a resource, or a component whose saved form can name an asset
/// ([`holders`](Self::holders)).
pub struct AssetReferenceRegistration {
    /// The holder's name.
    pub holder: &'static str,
    /// How the holder's references are read.
    pub scan: ReferenceScan,
}

impl AssetReferenceRegistration {
    /// Returns the registration of the component `T`, named `holder`: its scan reads every row of it.
    ///
    /// It holds references when `names_assets` says its saved form can name an asset.
    pub const fn component<T: Component + AssetReferences>(
        holder: &'static str,
        names_assets: fn() -> bool,
    ) -> Self {
        Self {
            holder,
            scan: ReferenceScan::Component {
                key: ComponentKey::of::<T>,
                names_assets,
                scan: scan_rows::<T>,
                scan_page: scan_page_rows::<T>,
                scan_changed: scan_rows_changed::<T>,
                read_changed: read_rows_changed::<T>,
            },
        }
    }

    /// Returns the registration of the resource `T`, named `holder`: its scan reads the runtime's.
    pub const fn resource<T: AssetReferences + Send + Sync + 'static>(
        holder: &'static str,
    ) -> Self {
        Self {
            holder,
            scan: ReferenceScan::Resource {
                scan: scan_resource::<T>,
                scan_building: scan_resource_building::<T>,
            },
        }
    }

    /// Returns the registrations of the holders of asset references: every
    /// resource, and each component whose saved form can name an asset.
    pub fn holders() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>
            .into_iter()
            .filter(|registration| registration.holds_references())
    }

    /// Returns whether the holder can hold asset references: a resource, or a
    /// component whose saved form can name an asset, as its traced schema says.
    pub fn holds_references(&self) -> bool {
        match self.scan {
            ReferenceScan::Component { names_assets, .. } => names_assets(),
            ReferenceScan::Resource { .. } => true,
        }
    }
}

inventory::collect!(AssetReferenceRegistration);

/// Appends what every row of the component `T` in `world` names, whatever its layout.
///
/// A row stored whole is read in place; a field-SoA row is copied out first.
fn scan_rows<T: Component + AssetReferences>(world: &World, out: &mut Vec<NamedAsset>) {
    for entity in world.holders(ComponentKey::of::<T>()) {
        match world.get::<T>(entity) {
            Some(value) => value.references(out),
            None => {
                if let Some(value) = world.clone_component::<T>(entity) {
                    value.references(out);
                }
            }
        }
    }
}

/// Appends what each row of the component `T` page `page_id` of `world` holds names.
fn scan_page_rows<T: Component + AssetReferences>(
    world: &World,
    page_id: usize,
    out: &mut Vec<NamedAsset>,
) {
    for entity in world.page_holders(ComponentKey::of::<T>(), page_id) {
        match world.get::<T>(entity) {
            Some(value) => value.references(out),
            None => {
                if let Some(value) = world.clone_component::<T>(entity) {
                    value.references(out);
                }
            }
        }
    }
}

/// Appends what each row of `T` written since `since` names, building nothing.
fn read_rows_changed<T: Component + AssetReferences>(
    world: &World,
    since: Tick,
    out: &mut Vec<NamedAsset>,
) {
    for entity in world.holders_changed_since(ComponentKey::of::<T>(), since) {
        match world.get::<T>(entity) {
            Some(value) => value.references(out),
            None => {
                if let Some(value) = world.clone_component::<T>(entity) {
                    value.references(out);
                }
            }
        }
    }
}

/// Appends what each row of `T` written since `since` names, building into `store` each local source it lacks.
fn scan_rows_changed<T: Component + AssetReferences>(
    world: &World,
    since: Tick,
    store: &AssetStore,
    out: &mut Vec<NamedAsset>,
) {
    for entity in world.holders_changed_since(ComponentKey::of::<T>(), since) {
        match world.get::<T>(entity) {
            Some(value) => value.references_building(store, out),
            None => {
                if let Some(value) = world.clone_component::<T>(entity) {
                    value.references_building(store, out);
                }
            }
        }
    }
}

/// Appends what the resource `T` of `runtime` names, building into `store` each local source it lacks.
fn scan_resource_building<T: AssetReferences + Send + Sync + 'static>(
    runtime: &Runtime,
    store: &AssetStore,
    out: &mut Vec<NamedAsset>,
) {
    if let Some(resource) = runtime.resources.get::<T>() {
        resource.references_building(store, out);
    }
}

/// Appends what the resource `T` of `runtime` names, nothing when the runtime holds none.
fn scan_resource<T: AssetReferences + Send + Sync + 'static>(
    runtime: &Runtime,
    out: &mut Vec<NamedAsset>,
) {
    if let Some(resource) = runtime.resources.get::<T>() {
        resource.references(out);
    }
}

#[cfg(test)]
mod tests {
    use khora_core::renderer::api::gpu_scene::Mesh;

    use super::*;
    use crate::ecs::{AssetRef, Transform};
    use crate::gpu::ibl::EnvironmentMap;

    /// The holders are the resources and the components whose saved form can
    /// name an asset; every other component is registered but no holder.
    #[test]
    fn holders_are_resources_and_components_naming_assets() {
        let holds = |key: ComponentKey| {
            AssetReferenceRegistration::holders().any(|registration| {
                matches!(registration.scan, ReferenceScan::Component { key: of, .. } if of() == key)
            })
        };
        assert!(holds(ComponentKey::of::<AssetRef<Mesh>>()));
        assert!(!holds(ComponentKey::of::<Transform>()));
        assert!(
            inventory::iter::<AssetReferenceRegistration>
                .into_iter()
                .any(|registration| registration.holder == "Transform"
                    && !registration.holds_references()),
            "`Transform` is registered, and holds no reference"
        );
        assert!(AssetReferenceRegistration::holders()
            .any(|registration| registration.holder == "EnvironmentMap"));
        assert!(
            AssetReferenceRegistration::resource::<EnvironmentMap>("EnvironmentMap")
                .holds_references()
        );
    }
}
