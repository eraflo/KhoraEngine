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

//! [`NamedSet`], the assets a world names and what their stored copies name in turn.

use std::collections::HashSet;

use khora_core::asset::{AssetKind, AssetUUID, NamedAsset};
use khora_core::Runtime;

use super::{
    declared_references, AssetReferenceRegistration, AssetStore, AssetValueRegistration,
    ReferenceScan,
};
use crate::ecs::World;

/// The assets, by uuid and kind, a world's references name, with what their stored copies name.
#[derive(Debug, Default)]
pub struct NamedSet {
    /// Every named asset, by uuid and kind.
    named: HashSet<(AssetUUID, AssetKind)>,
}

impl NamedSet {
    /// Returns what `world`, its declared fields and `runtime`'s resources name, closed over `store`.
    ///
    /// Each named copy `store` holds adds what it names, transitively. A value
    /// `store` holds that nothing names is no root: what it names is not named through it.
    pub fn scan(world: &World, runtime: &Runtime, store: &AssetStore) -> NamedSet {
        let mut pending = Vec::new();
        for registration in AssetReferenceRegistration::holders() {
            match registration.scan {
                ReferenceScan::Component { scan, .. } => scan(world, &mut pending),
                ReferenceScan::Resource { scan, .. } => scan(runtime, &mut pending),
            }
        }
        declared_references(world, &mut pending);

        let mut set = NamedSet::default();
        while let Some(NamedAsset { uuid, kind, .. }) = pending.pop() {
            if !set.named.insert((uuid, kind)) {
                continue;
            }
            if let Some(binding) = AssetValueRegistration::of_kind(kind) {
                (binding.dependencies_of)(store, uuid, &mut pending);
            }
        }
        set
    }

    /// Returns whether the set names `uuid` as an asset of `kind`.
    pub fn names(&self, uuid: AssetUUID, kind: AssetKind) -> bool {
        self.named.contains(&(uuid, kind))
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, AssetHandle, InlineMaterial, Material, StandardMaterial};
    use khora_core::renderer::api::gpu_scene::Mesh;
    use khora_core::script::{ErgonType, ScriptValue};

    use super::*;
    use crate::ecs::{
        AssetRef, ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout,
        RuntimeComponentDecl, SemanticDomain, Transform,
    };
    use crate::gpu::ibl::EnvironmentMap;

    /// Declares `Turret { Sound? shot; }` in `world`; returns its key.
    fn declare_turret(world: &mut World) -> ComponentKey {
        let ty = ErgonType::Optional(Box::new(ErgonType::Asset(kinds::SOUND)));
        let layout = PackedLayout::typed(
            vec![PackedField {
                name: "shot".to_owned(),
                kind: FieldKind::of(&ty),
                default: ScriptValue::Null,
            }],
            vec![ty],
        )
        .expect("a valid layout");
        world
            .register_runtime_component(RuntimeComponentDecl {
                name: "Turret".to_owned(),
                domain: SemanticDomain::Spatial,
                provenance: ComponentProvenance::Authored,
                resumable: false,
                layout,
            })
            .expect("`Turret` registers")
    }

    /// A material whose base colour names `texture`.
    fn painted(texture: AssetUUID) -> Box<dyn Material> {
        Box::new(StandardMaterial {
            base_color_texture: Some(texture),
            ..Default::default()
        })
    }

    /// Puts `material` into `store` under `uuid`.
    fn store_material(store: &AssetStore, uuid: AssetUUID, material: Box<dyn Material>) {
        store
            .store::<Box<dyn Material>>()
            .write()
            .expect("the store's lock")
            .insert(uuid, AssetHandle::new(material));
    }

    khora_core::register_asset_kind!(
        /// A test-only kind whose values name other links.
        const LINK = "named_set_link"
    );

    /// A link: the other links it names.
    #[derive(Debug)]
    struct Link(Vec<AssetUUID>);

    impl khora_core::asset::Stored for Link {}

    impl khora_core::asset::Asset for Link {
        const KIND: AssetKind = LINK;
        type LocalSource = khora_core::asset::NoLocalSource;

        fn dependencies(&self, out: &mut Vec<NamedAsset>) {
            out.extend(self.0.iter().map(|uuid| NamedAsset::asset(*uuid, LINK)));
        }
    }

    inventory::submit!(AssetValueRegistration::of::<Link>());

    /// A resource naming the first link of a chain.
    #[derive(serde::Serialize)]
    struct FirstLink(AssetRef<Link>);

    inventory::submit! {
        AssetReferenceRegistration::resource::<FirstLink>("FirstLink")
    }

    /// Puts a link naming `names` into `store` under `uuid`.
    fn store_link(store: &AssetStore, uuid: AssetUUID, names: &[AssetUUID]) {
        store
            .store::<Link>()
            .write()
            .expect("the store's lock")
            .insert(uuid, AssetHandle::new(Link(names.to_vec())));
    }

    /// What a named copy names is named however deep it lies, and a cycle ends.
    ///
    /// A link the chain never reaches is not named.
    #[test]
    fn the_named_set_closes_over_chains_and_cycles() {
        let [first, second, third, fourth, apart] =
            ["first", "second", "third", "fourth", "apart"].map(AssetUUID::new_v5);
        let store = AssetStore::new();
        store_link(&store, first, &[second]);
        store_link(&store, second, &[third]);
        store_link(&store, third, &[fourth, first]);
        store_link(&store, fourth, &[second]);
        store_link(&store, apart, &[first]);
        let mut runtime = Runtime::default();
        runtime.resources.insert(FirstLink(AssetRef::Asset(first)));

        let named = NamedSet::scan(&World::new(), &runtime, &store);

        for (uuid, depth) in [(first, 0), (second, 1), (third, 2), (fourth, 3)] {
            assert!(named.names(uuid, LINK), "the link {depth} deep is named");
        }
        assert!(
            !named.names(apart, LINK),
            "a stored link naming the chain is not named by it"
        );
    }

    /// A component, a resource and a declared field name their assets; a named material its textures.
    ///
    /// A material the store holds that nothing names names nothing through it.
    #[test]
    fn the_named_set_holds_what_the_world_names_and_what_that_names() {
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let sky = AssetUUID::new_v5("textures/sky.png");
        let shot = AssetUUID::new_v5("sounds/shot.ogg");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let wall = AssetUUID::new_v5("textures/wall.png");
        let moss = AssetUUID::new_v5("textures/moss.png");
        let tile = AssetUUID::new_v5("materials/tile.kmat");
        let roof = AssetUUID::new_v5("textures/roof.png");

        let mut world = World::new();
        world.spawn(AssetRef::<Mesh>::Asset(rock));
        world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
        let inline = AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(painted(moss)));
        let inline_uuid = inline.uuid();
        world.spawn(inline);
        let turret = declare_turret(&mut world);
        let gunner = world.spawn(Transform::identity());
        world
            .add_runtime_component(
                gunner,
                turret,
                &ScriptValue::Struct(vec![("shot".to_owned(), ScriptValue::Asset(shot))]),
            )
            .expect("`Turret` attaches");
        let mut runtime = Runtime::default();
        runtime.resources.insert(EnvironmentMap::from_asset(sky));
        let store = AssetStore::new();
        store_material(&store, brick, painted(wall));
        store_material(&store, inline_uuid, painted(moss));
        store_material(&store, tile, painted(roof));

        let named = NamedSet::scan(&world, &runtime, &store);

        assert!(named.names(rock, kinds::MESH), "a component's reference");
        assert!(named.names(sky, kinds::TEXTURE), "a resource's reference");
        assert!(named.names(shot, kinds::SOUND), "a declared field");
        assert!(
            named.names(brick, kinds::MATERIAL),
            "a material an entity names"
        );
        assert!(
            named.names(wall, kinds::TEXTURE),
            "a texture a named material names"
        );
        assert!(
            named.names(moss, kinds::TEXTURE),
            "a texture an entity's inline material names"
        );
        assert!(
            !named.names(tile, kinds::MATERIAL),
            "a stored material nothing names"
        );
        assert!(
            !named.names(roof, kinds::TEXTURE),
            "a texture only a stored, unnamed material names"
        );
        assert!(
            !named.names(rock, kinds::TEXTURE),
            "an asset is named as its own kind only"
        );
    }
}
