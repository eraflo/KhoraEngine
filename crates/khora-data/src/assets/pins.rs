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

//! [`AssetPins`]: the assets a game keeps alive by scope, whatever its entities name.

use std::collections::HashMap;
use std::sync::Mutex;

use khora_core::asset::{AssetKind, AssetUUID, NamedAsset, ReferenceForm};
use khora_core::sync::LockExt;
use serde::Serialize;

use super::{references_keeping_sources, AssetStore, LocalPayload};

/// The assets pinned by scope: each is named while a scope pins it.
///
/// A ledger of the [`AssetStore`] (`store.ledger::<AssetPins>()`). A pinned
/// asset is a root of the named set, named by no holder: it never falls
/// asleep, and neither its stored value nor its device copies are freed. A
/// reference pinned whole keeps the local sources it carries, so their values
/// can be built again though no entity carries them.
#[derive(Debug, Default)]
pub struct AssetPins {
    /// What each scope pins, by scope.
    scopes: Mutex<HashMap<String, Scope>>,
}

impl AssetPins {
    /// Pins `asset` under `scope`, keeping it named until that scope is unpinned.
    ///
    /// A local asset pinned by its name alone keeps its bytes: nothing could
    /// build it again once no entity carries its source.
    pub fn pin(&self, scope: &str, asset: NamedAsset) {
        let mut scopes = self.scopes.lock_recovered();
        let pinned = &mut scopes.entry(scope.to_owned()).or_default().assets;
        if !pinned.contains(&asset) {
            pinned.push(asset);
        }
    }

    /// Pins under `scope` what `reference` names, with the local sources it carries.
    ///
    /// `reference` is any value naming assets: an `AssetRef`, a component.
    pub fn pin_reference<T: Serialize + ?Sized>(&self, scope: &str, reference: &T) {
        let (mut named, mut sources) = (Vec::new(), Vec::new());
        references_keeping_sources(reference, &mut named, &mut sources);
        let mut scopes = self.scopes.lock_recovered();
        let pinned = scopes.entry(scope.to_owned()).or_default();
        for asset in named {
            if !pinned.assets.contains(&asset) {
                pinned.assets.push(asset);
            }
        }
        for source in sources {
            if !pinned.sources.iter().any(|kept| kept.uuid == source.uuid) {
                pinned.sources.push(source);
            }
        }
    }

    /// Releases every asset `scope` pins; one another scope pins stays pinned.
    ///
    /// A local source the scope kept passes to a scope still pinning its value
    /// and keeping no source of it: the value can still be built again.
    pub fn unpin(&self, scope: &str) {
        let mut scopes = self.scopes.lock_recovered();
        let Some(released) = scopes.remove(scope) else {
            return;
        };
        for source in released.sources {
            let kept = scopes.values().any(|other| {
                other
                    .sources
                    .iter()
                    .any(|kept| kept.uuid == source.uuid && kept.kind == source.kind)
            });
            if kept {
                continue;
            }
            let pinning = scopes.values_mut().find(|other| {
                other
                    .assets
                    .iter()
                    .any(|asset| asset.uuid == source.uuid && asset.kind == source.kind)
            });
            if let Some(pinning) = pinning {
                pinning.sources.push(source);
            }
        }
    }

    /// Returns every asset some scope pins, each once.
    pub fn pinned(&self) -> Vec<NamedAsset> {
        let mut pinned: Vec<NamedAsset> = self
            .scopes
            .lock_recovered()
            .values()
            .flat_map(|scope| scope.assets.iter().copied())
            .collect();
        pinned.sort_unstable();
        pinned.dedup();
        pinned
    }

    /// Builds into `store` the local value `uuid` of `kind` from a source a pin keeps; returns whether it was built.
    ///
    /// A value shed is restored under its generation.
    pub fn rebuild(&self, store: &AssetStore, uuid: AssetUUID, kind: AssetKind) -> bool {
        let source = self
            .scopes
            .lock_recovered()
            .values()
            .flat_map(|scope| scope.sources.iter())
            .find(|source| source.uuid == uuid && source.kind == kind)
            .cloned();
        let Some(source) = source else {
            return false;
        };
        match source.build(store) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("the pinned {kind} {uuid} could not be built again: {error}");
                false
            }
        }
    }

    /// Returns whether a pin names the local `uuid` of `kind` without keeping its source.
    ///
    /// Such a value keeps its bytes: the pin could not build it again.
    pub fn pins_local_without_source(&self, uuid: AssetUUID, kind: AssetKind) -> bool {
        let scopes = self.scopes.lock_recovered();
        let named = scopes.values().any(|scope| {
            scope.assets.iter().any(|asset| {
                asset.uuid == uuid && asset.kind == kind && asset.form == ReferenceForm::Local
            })
        });
        named
            && !scopes.values().any(|scope| {
                scope
                    .sources
                    .iter()
                    .any(|source| source.uuid == uuid && source.kind == kind)
            })
    }
}

/// What one scope pins.
#[derive(Debug, Default)]
struct Scope {
    /// The assets it names.
    assets: Vec<NamedAsset>,
    /// The local sources of the references it pinned.
    sources: Vec<LocalPayload>,
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{
        kinds, AssetHandle, AssetUUID, Material, ReferenceForm, StandardMaterial,
    };
    use khora_core::Runtime;

    use super::*;
    use crate::assets::{AssetReferenceRegistration, AssetStore, NamedIndex, NamedSet};
    use crate::ecs::World;

    /// Puts a material whose base colour names `texture` into `store` under `uuid`.
    fn store_painted(store: &AssetStore, uuid: AssetUUID, texture: AssetUUID) {
        let material: Box<dyn Material> = Box::new(StandardMaterial {
            base_color_texture: Some(texture),
            ..Default::default()
        });
        store
            .store::<Box<dyn Material>>()
            .write()
            .expect("the store's lock")
            .insert(uuid, AssetHandle::new(material));
    }

    /// Returns the names of every registered reference holder.
    fn every_holder() -> Vec<&'static str> {
        AssetReferenceRegistration::holders()
            .map(|registration| registration.holder)
            .collect()
    }

    /// **A pinned asset is named with no entity naming it, and what its stored copy names is named too.**
    ///
    /// No holder names it; a value pinned made in code is named as made. A
    /// named index answers as the full scan.
    #[test]
    fn a_pinned_asset_is_named() {
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let wall = AssetUUID::new_v5("textures/wall.png");
        let carved = AssetUUID::new_v5("carved in code");
        let store = AssetStore::new();
        store_painted(&store, brick, wall);
        let (world, runtime) = (World::new(), Runtime::default());
        let pins = store.ledger::<AssetPins>();

        pins.pin("level", NamedAsset::asset(rock, kinds::MESH));
        pins.pin("level", NamedAsset::asset(brick, kinds::MATERIAL));
        pins.pin(
            "level",
            NamedAsset {
                uuid: carved,
                kind: kinds::MESH,
                form: ReferenceForm::Made,
            },
        );

        let named = NamedSet::scan(&world, &runtime, &store);
        assert!(named.names(rock, kinds::MESH), "a pinned mesh is named");
        assert!(
            named.names(brick, kinds::MATERIAL),
            "a pinned material is named"
        );
        assert!(
            named.names(wall, kinds::TEXTURE),
            "the texture a pinned material names is named through it"
        );
        assert!(
            named.names_made(carved, kinds::MESH),
            "a value pinned made in code is named as made"
        );
        assert!(
            !named.names_made(rock, kinds::MESH),
            "a pinned file's mesh is not named as made"
        );
        assert!(
            !named.named_by(&every_holder(), rock, kinds::MESH),
            "no holder names a pinned asset"
        );
        let mut index = NamedIndex::default();
        index.refresh(&world, &runtime, &store);
        assert_eq!(*index.named(), named, "the index answers as the full scan");
    }

    /// **Unpinning a scope releases only what no other scope pins.**
    ///
    /// Two scopes pin one mesh, the first a second mesh as well. Unpinning the
    /// first leaves the shared mesh pinned and named, each once; unpinning the
    /// second releases it.
    #[test]
    fn unpinning_a_scope_releases_only_it() {
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let pebble = AssetUUID::new_v5("meshes/pebble.obj");
        let store = AssetStore::new();
        let (world, runtime) = (World::new(), Runtime::default());
        let pins = store.ledger::<AssetPins>();
        let shared = NamedAsset::asset(rock, kinds::MESH);
        pins.pin("level1", shared);
        pins.pin("level1", NamedAsset::asset(pebble, kinds::MESH));
        pins.pin("level2", shared);
        assert_eq!(
            pins.pinned()
                .iter()
                .filter(|asset| **asset == shared)
                .count(),
            1,
            "an asset two scopes pin is listed once"
        );

        pins.unpin("level1");
        assert_eq!(
            pins.pinned(),
            vec![shared],
            "the other scope still pins the shared mesh"
        );
        let named = NamedSet::scan(&world, &runtime, &store);
        assert!(
            named.names(rock, kinds::MESH),
            "the shared mesh stays named"
        );
        assert!(
            !named.names(pebble, kinds::MESH),
            "the mesh only the first scope pinned is released"
        );

        pins.unpin("level2");
        assert!(pins.pinned().is_empty(), "no scope pins anything");
        assert!(
            !NamedSet::scan(&world, &runtime, &store).names(rock, kinds::MESH),
            "nothing pins the shared mesh any more"
        );
    }

    /// **Pinning a value pins every reference it holds, each in its form, and keeps its local sources.**
    ///
    /// A value holds a file's mesh, a mesh made in code and an inline
    /// material. Each is pinned in its form; the inline material's source is
    /// kept, so it may be shed, and it is built from the pin into a store
    /// that lacks it.
    #[test]
    fn pinning_a_value_pins_every_reference_it_holds() {
        use crate::ecs::AssetRef;
        use khora_core::asset::InlineMaterial;
        use khora_core::renderer::api::gpu_scene::Mesh;

        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let carved = AssetUUID::new_v5("carved in code");
        let inline =
            AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(StandardMaterial {
                roughness: 0.3,
                ..Default::default()
            })));
        let value = (
            AssetRef::<Mesh>::Asset(rock),
            AssetRef::<Mesh>::Made(carved),
            inline.clone(),
        );
        let store = AssetStore::new();
        let pins = store.ledger::<AssetPins>();

        pins.pin_reference("level", &value);

        let pinned = pins.pinned();
        for (uuid, kind, form) in [
            (rock, kinds::MESH, ReferenceForm::Asset),
            (carved, kinds::MESH, ReferenceForm::Made),
            (inline.uuid(), kinds::MATERIAL, ReferenceForm::Local),
        ] {
            assert!(
                pinned.contains(&NamedAsset { uuid, kind, form }),
                "{form:?} {kind} pinned: {pinned:?}"
            );
        }
        assert!(
            !pins.pins_local_without_source(inline.uuid(), kinds::MATERIAL),
            "the inline material's source is kept"
        );
        assert!(
            pins.rebuild(&store, inline.uuid(), kinds::MATERIAL),
            "the inline material is built from the pin"
        );
        assert!(
            store
                .store::<Box<dyn Material>>()
                .read()
                .expect("the store's lock")
                .contains(&inline.uuid()),
            "into the store"
        );
    }
}
