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

//! [`AssetReferences`], the assets a value names.

use khora_core::asset::NamedAsset;
use serde::Serialize;

use super::reference_collector::ReferenceCollector;
use super::LocalPayload;
use crate::assets::AssetStore;

/// Lists the assets a value names, each by its uuid and its kind.
///
/// A value names what its saved form names: it is walked through serde, the
/// path a save writes it by, so what is listed and what is saved agree.
/// `AssetRef<A>` names one asset (a local source by the uuid of its content);
/// any value holding references names each of them, however it holds them
/// (structs, enums, lists, maps, options, a type of your own). Every
/// `Serialize` type implements it; `#[derive(Component)]` implements it for a
/// component through the fields its mirror saves, so a `#[component(skip)]`
/// field names nothing:
///
/// ```
/// # use khora_core::asset::AssetUUID;
/// # use khora_core::renderer::api::gpu_scene::Mesh;
/// # use khora_data::assets::AssetReferences;
/// # use khora_data::ecs::AssetRef;
/// # use khora_macros::Component;
/// # mod assets { pub use khora_data::assets::*; }
/// # mod ecs { pub use khora_data::ecs::*; }
/// # mod scene { pub use khora_data::scene::*; }
/// /// One slot of a kit: a struct of its own, holding a reference.
/// #[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
/// struct Slot {
///     mesh: AssetRef<Mesh>,
/// }
///
/// #[derive(Clone, Debug, Default, Component)]
/// struct Kit {
///     worn: Option<AssetRef<Mesh>>,
///     slots: Vec<Slot>,
/// }
///
/// # fn main() {
/// let rock = AssetUUID::new_v5("meshes/rock.gltf");
/// let kit = Kit {
///     worn: Some(AssetRef::Asset(rock)),
///     slots: vec![Slot { mesh: AssetRef::Asset(rock) }],
/// };
/// let mut out = Vec::new();
/// kit.references(&mut out);
/// assert_eq!(out.len(), 2);
/// # }
/// ```
pub trait AssetReferences {
    /// Appends to `out` every asset the value names, made in code or not.
    ///
    /// A value whose own serialization fails names what was walked before it
    /// failed; the failure is logged as a warning.
    fn references(&self, out: &mut Vec<NamedAsset>);

    /// Appends to `out` what [`references`](Self::references) lists, and
    /// builds into `store` each local source it lacks.
    ///
    /// A local source is built through its kind's
    /// [`LocalSourceRegistration`](crate::assets::LocalSourceRegistration)
    /// and inserted under the uuid of its content, once per distinct content;
    /// a source that fails to build is logged as a warning.
    fn references_building(&self, store: &AssetStore, out: &mut Vec<NamedAsset>);
}

/// Names what the value's serialized form names, walked without writing it.
impl<T: Serialize + ?Sized> AssetReferences for T {
    fn references(&self, out: &mut Vec<NamedAsset>) {
        if let Err(error) = self.serialize(&mut ReferenceCollector::new(out)) {
            log::warn!("a value could not be walked for the assets it names: {error}");
        }
    }

    fn references_building(&self, store: &AssetStore, out: &mut Vec<NamedAsset>) {
        if let Err(error) = self.serialize(&mut ReferenceCollector::building(out, store)) {
            log::warn!("a value could not be walked for the assets it names: {error}");
        }
    }
}

/// Appends to `out` what `value` names, and to `kept` each local source it carries, as bytes.
pub(crate) fn references_keeping_sources<T: Serialize + ?Sized>(
    value: &T,
    out: &mut Vec<NamedAsset>,
    kept: &mut Vec<LocalPayload>,
) {
    if let Err(error) = value.serialize(&mut ReferenceCollector::keeping(out, kept)) {
        log::warn!("a value could not be walked for the assets it names: {error}");
    }
}
