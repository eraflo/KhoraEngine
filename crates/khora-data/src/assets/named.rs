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

use khora_core::asset::{AssetKind, AssetUUID, NamedAsset, ReferenceForm};
use khora_core::Runtime;

use super::{
    declared_references, AssetPins, AssetReferenceRegistration, AssetStore, AssetValueRegistration,
    ReferenceScan,
};
use crate::ecs::World;

/// The assets, by uuid and kind, a world's references name, with what their stored copies name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NamedSet {
    /// Every named asset, by uuid and kind.
    named: HashSet<(AssetUUID, AssetKind)>,
    /// What each reference holder names itself, by the holder's name.
    named_by: HashSet<(&'static str, AssetUUID, AssetKind)>,
    /// The assets named as values made in code, which no file gives back.
    made: HashSet<(AssetUUID, AssetKind)>,
    /// The assets a pin names, whatever else names them.
    pinned: HashSet<(AssetUUID, AssetKind)>,
}

impl NamedSet {
    /// Returns what `world`, its declared fields and `runtime`'s resources name, closed over `store`.
    ///
    /// What the photos laid on `world` name is named too, by the holders naming it there.
    /// Each named copy `store` holds adds what it names, transitively. A value
    /// `store` holds that nothing names is no root: what it names is not named through it.
    pub fn scan(world: &World, runtime: &Runtime, store: &AssetStore) -> NamedSet {
        let mut set = NamedSet::default();
        let mut pending = Vec::new();
        for registration in AssetReferenceRegistration::holders() {
            set.scan_holder(registration, world, runtime, &mut pending);
        }
        declared_references(world, &mut pending);
        // What a photo laid on the world names is kept, for the world to go back to it.
        for (_, photo) in world.laid_sheets() {
            for registration in AssetReferenceRegistration::holders() {
                if matches!(registration.scan, ReferenceScan::Component { .. }) {
                    set.scan_holder(registration, photo, runtime, &mut pending);
                }
            }
            declared_references(photo, &mut pending);
        }
        let pinned = store.ledger::<AssetPins>().pinned();
        set.pinned = pinned
            .iter()
            .map(|asset| (asset.uuid, asset.kind))
            .collect();
        pending.extend(pinned);
        set.close(pending, store);
        set
    }

    /// Returns the set `roots` name, closed over `store`.
    ///
    /// `named_by` says which holder names which root, `pinned` which a pin
    /// names; `roots` holds every root, holder or not.
    pub(crate) fn closed(
        named_by: HashSet<(&'static str, AssetUUID, AssetKind)>,
        pinned: HashSet<(AssetUUID, AssetKind)>,
        roots: Vec<NamedAsset>,
        store: &AssetStore,
    ) -> NamedSet {
        let mut set = NamedSet {
            named_by,
            pinned,
            ..NamedSet::default()
        };
        set.close(roots, store);
        set
    }

    /// Names everything `pending` names, and what each stored copy of it names in turn.
    fn close(&mut self, mut pending: Vec<NamedAsset>, store: &AssetStore) {
        while let Some(NamedAsset { uuid, kind, form }) = pending.pop() {
            if form == ReferenceForm::Made {
                self.made.insert((uuid, kind));
            }
            if !self.named.insert((uuid, kind)) {
                continue;
            }
            if let Some(binding) = AssetValueRegistration::of_kind(kind) {
                (binding.dependencies_of)(store, uuid, &mut pending);
            }
        }
    }

    /// Returns what the listed reference holders of `world` and `runtime` name themselves.
    ///
    /// Read from those holders alone, by their registered names: what their
    /// assets name in turn is not followed.
    pub fn scan_holders(world: &World, runtime: &Runtime, holders: &[&str]) -> NamedSet {
        let mut set = NamedSet::default();
        let mut named = Vec::new();
        for registration in AssetReferenceRegistration::holders() {
            if holders.contains(&registration.holder) {
                set.scan_holder(registration, world, runtime, &mut named);
            }
        }
        set.named
            .extend(named.into_iter().map(|asset| (asset.uuid, asset.kind)));
        set
    }

    /// Appends what `registration`'s holder names to `out`, recording it as named by that holder.
    fn scan_holder(
        &mut self,
        registration: &'static AssetReferenceRegistration,
        world: &World,
        runtime: &Runtime,
        out: &mut Vec<NamedAsset>,
    ) {
        let start = out.len();
        match registration.scan {
            ReferenceScan::Component { scan, .. } => scan(world, out),
            ReferenceScan::Resource { scan, .. } => scan(runtime, out),
        }
        self.named_by.extend(
            out[start..]
                .iter()
                .map(|asset| (registration.holder, asset.uuid, asset.kind)),
        );
    }

    /// Returns whether the set names `uuid` as an asset of `kind`.
    pub fn names(&self, uuid: AssetUUID, kind: AssetKind) -> bool {
        self.named.contains(&(uuid, kind))
    }

    /// Returns whether the set names `uuid`, of `kind`, as a value made in code.
    pub fn names_made(&self, uuid: AssetUUID, kind: AssetKind) -> bool {
        self.made.contains(&(uuid, kind))
    }

    /// Returns whether a pin names `uuid` as an asset of `kind`.
    ///
    /// A pin keeps every copy made of what it names, though none of the
    /// holders a residency reads names it.
    pub fn pinned(&self, uuid: AssetUUID, kind: AssetKind) -> bool {
        self.pinned.contains(&(uuid, kind))
    }

    /// Returns whether one of `holders` itself names `uuid` as an asset of `kind`.
    pub fn named_by(&self, holders: &[&'static str], uuid: AssetUUID, kind: AssetKind) -> bool {
        holders
            .iter()
            .any(|holder| self.named_by.contains(&(*holder, uuid, kind)))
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
                &ScriptValue::Struct(vec![(
                    "shot".to_owned(),
                    ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                        khora_core::asset::NamedAsset::asset(shot, khora_core::asset::kinds::SOUND),
                    )),
                )]),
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

    /// **A scan of listed holders reads what they name themselves.**
    ///
    /// It records which holder names what: neither another holder's names nor
    /// what a named material names in turn.
    #[test]
    fn scan_holders_reads_only_the_listed_holders_direct_names() {
        let badge = AssetUUID::new_v5("textures/badge.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let mut world = World::new();
        world.spawn(crate::ui::UiImage {
            texture: Some(AssetRef::Asset(badge)),
        });
        world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
        world.spawn(AssetRef::<Mesh>::Asset(rock));

        let named = NamedSet::scan_holders(&world, &Runtime::default(), &["UiImage"]);

        assert!(named.names(badge, kinds::TEXTURE));
        assert!(named.named_by(&["UiImage"], badge, kinds::TEXTURE));
        assert!(
            !named.names(brick, kinds::MATERIAL),
            "another holder's name"
        );
        assert!(!named.names(rock, kinds::MESH), "another holder's name");
    }

    /// **`named_by` answers for the listed holders only**, whatever else names the asset.
    #[test]
    fn named_by_answers_for_the_listed_holders_only() {
        let wall = AssetUUID::new_v5("textures/wall.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let mut world = World::new();
        world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
        let store = AssetStore::new();
        store_material(&store, brick, painted(wall));

        let named = NamedSet::scan(&world, &Runtime::default(), &store);

        assert!(
            named.names(wall, kinds::TEXTURE),
            "the premise: a material names it"
        );
        assert!(
            !named.named_by(&["UiImage"], wall, kinds::TEXTURE),
            "no UI image names it"
        );
    }

    /// **What a shed copy names stays named.**
    ///
    /// A material a component names is shed: its bytes are gone, and the
    /// texture it names is named all the same.
    #[test]
    fn what_a_shed_copy_names_stays_named() {
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let wall = AssetUUID::new_v5("textures/wall.png");
        let store = AssetStore::new();
        store_material(&store, brick, painted(wall));
        let mut world = World::new();
        world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
        assert!(
            store
                .store::<Box<dyn Material>>()
                .write()
                .expect("the store's lock")
                .shed(&brick),
            "the premise: the material is shed"
        );

        let named = NamedSet::scan(&world, &Runtime::default(), &store);

        assert!(named.names(brick, kinds::MATERIAL), "the material is named");
        assert!(
            named.names(wall, kinds::TEXTURE),
            "the texture the shed material names is named"
        );
    }

    /// **A value made in code is named as made; one read from a file is not.**
    #[test]
    fn names_made_answers_for_the_made_form_only() {
        let made = AssetUUID::new_v5("made rock");
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let mut world = World::new();
        world.spawn(AssetRef::<Mesh>::Made(made));
        world.spawn(AssetRef::<Mesh>::Asset(rock));

        let named = NamedSet::scan(&world, &Runtime::default(), &AssetStore::new());

        assert!(named.names(made, kinds::MESH) && named.names_made(made, kinds::MESH));
        assert!(named.names(rock, kinds::MESH), "the file's mesh is named");
        assert!(!named.names_made(rock, kinds::MESH), "but not as made");
        assert!(
            !named.names_made(made, kinds::TEXTURE),
            "as its own kind only"
        );
    }
}
