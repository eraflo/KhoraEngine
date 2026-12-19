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

//! [`AssetValueRegistration`], the Rust type an asset kind's values have, and
//! the bindings of the kinds whose values core defines.

use std::any::{Any, TypeId};
use std::sync::OnceLock;

use khora_core::asset::font::Font;
use khora_core::asset::{Asset, AssetHandle, AssetKind, AssetUUID, Material, NamedAsset};
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::sync::RwLockExt;

use super::{ArrivalKind, ArrivalsRead, AssetStore, Followed};

/// Puts a boxed value into a store under a uuid; gives back a value of another type.
pub type InsertFn =
    fn(&AssetStore, AssetUUID, Box<dyn Any + Send>) -> Result<(), Box<dyn Any + Send>>;

/// Puts a boxed value back under a shed uuid of a store; gives back a value of another type.
///
/// `Ok(false)` when the uuid is not shed: nothing is put back.
pub type RestoreFn =
    fn(&AssetStore, AssetUUID, Box<dyn Any + Send>) -> Result<bool, Box<dyn Any + Send>>;

/// Binds an asset kind to the Rust type of its values.
///
/// One per kind whose values a reference names; a kind with no value type (a
/// scene, a script) has none.
pub struct AssetValueRegistration {
    /// The kind whose values have this type.
    pub kind: AssetKind,
    /// Returns the `TypeId` of the kind's values.
    pub value: fn() -> TypeId,
    /// Returns whether a store holds a copy of the kind's value under a uuid.
    pub holds: fn(&AssetStore, AssetUUID) -> bool,
    /// Puts a boxed value of the kind into a store under a uuid.
    ///
    /// A value of another type is given back.
    pub insert: InsertFn,
    /// Removes the copy a store holds under a uuid.
    pub remove: fn(&AssetStore, AssetUUID),
    /// Returns the generation of the copy a store holds, or keeps shed, under a uuid.
    pub generation: fn(&AssetStore, AssetUUID) -> Option<u64>,
    /// Returns the uuid of every copy of the kind a store holds.
    pub stored: fn(&AssetStore) -> Vec<AssetUUID>,
    /// Drops the bytes of the value a store holds under a uuid; returns whether it was shed.
    pub shed: fn(&AssetStore, AssetUUID) -> bool,
    /// Returns whether the copy a store keeps under a uuid is shed.
    pub is_shed: fn(&AssetStore, AssetUUID) -> bool,
    /// Puts a boxed value of the kind back under a shed uuid, under the generation it kept.
    pub restore: RestoreFn,
    /// Adds to a [`Followed`] what a reader of the kind's store learned since its last read.
    pub follow: fn(&AssetStore, &'static str, &mut Followed),
    /// Appends what changed since a reader's last read: each uuid whose value
    /// landed, was replaced or went; returns whether the reader must read the whole store.
    pub changed_since: fn(&AssetStore, &'static str, &mut Vec<AssetUUID>) -> bool,
    /// Appends to a list every asset the kind's values in a store name.
    pub stored_dependencies: fn(&AssetStore, &mut Vec<NamedAsset>),
    /// Appends to a list every asset the copy a store holds under a uuid names.
    ///
    /// Nothing when the store holds no copy of the kind under that uuid.
    pub dependencies_of: fn(&AssetStore, AssetUUID, &mut Vec<NamedAsset>),
}

impl AssetValueRegistration {
    /// Returns the binding of `A`'s kind to `A`.
    pub const fn of<A: Asset>() -> Self {
        Self {
            kind: A::KIND,
            value: TypeId::of::<A>,
            holds: holds::<A>,
            insert: insert::<A>,
            remove: remove::<A>,
            generation: generation::<A>,
            stored: stored::<A>,
            shed: shed::<A>,
            is_shed: is_shed::<A>,
            restore: restore::<A>,
            follow: follow::<A>,
            changed_since: changed_since::<A>,
            stored_dependencies: stored_dependencies::<A>,
            dependencies_of: dependencies_of::<A>,
        }
    }

    /// Returns the binding of `kind`, `None` for a kind whose values have no type.
    pub fn of_kind(kind: AssetKind) -> Option<&'static Self> {
        let table = table();
        table
            .by_kind
            .binary_search_by(|registration| registration.kind.cmp(&kind))
            .ok()
            .map(|at| table.by_kind[at])
    }

    /// Returns the binding of the kind whose values are of type `value`, if any.
    pub fn of_value(value: TypeId) -> Option<&'static Self> {
        let table = table();
        table
            .by_value
            .binary_search_by(|(type_id, _)| type_id.cmp(&value))
            .ok()
            .map(|at| table.by_value[at].1)
    }
}

/// Every [`AssetValueRegistration`], sorted by kind and by value type, read once.
struct BindingTable {
    /// The bindings, by kind.
    by_kind: Vec<&'static AssetValueRegistration>,
    /// The bindings, by the `TypeId` of their values.
    by_value: Vec<(TypeId, &'static AssetValueRegistration)>,
}

/// Returns the table of every submitted binding.
///
/// A kind is bound once; were it bound twice, either binding may be found.
fn table() -> &'static BindingTable {
    static TABLE: OnceLock<BindingTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut by_kind: Vec<&'static AssetValueRegistration> =
            inventory::iter::<AssetValueRegistration>
                .into_iter()
                .collect();
        by_kind.sort_by_key(|registration| registration.kind);
        let mut by_value: Vec<(TypeId, &'static AssetValueRegistration)> = by_kind
            .iter()
            .map(|registration| ((registration.value)(), *registration))
            .collect();
        by_value.sort_by_key(|(value, _)| *value);
        BindingTable { by_kind, by_value }
    })
}

/// Returns whether `store` holds an `A` under `uuid`.
fn holds<A: Asset>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read_recovered().contains(&uuid)
}

/// Puts `value` into `store`'s `Assets<A>` under `uuid`; gives it back when it is no `A`.
fn insert<A: Asset>(
    store: &AssetStore,
    uuid: AssetUUID,
    value: Box<dyn Any + Send>,
) -> Result<(), Box<dyn Any + Send>> {
    store.insert_boxed::<A>(uuid, value)
}

/// Removes the `A` `store` holds under `uuid`.
fn remove<A: Asset>(store: &AssetStore, uuid: AssetUUID) {
    store.store::<A>().write_recovered().remove(&uuid);
}

/// Returns the generation of the `A` `store` holds, or keeps shed, under `uuid`.
fn generation<A: Asset>(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store.store::<A>().read_recovered().generation(&uuid)
}

/// Returns the uuid of every `A` `store` holds.
fn stored<A: Asset>(store: &AssetStore) -> Vec<AssetUUID> {
    let assets = store.store::<A>();
    let assets = assets.read_recovered();
    assets.keys().chain(assets.shed_keys()).collect()
}

/// Drops the bytes of the `A` `store` holds under `uuid`; returns whether it was shed.
fn shed<A: Asset>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().write_recovered().shed(&uuid)
}

/// Returns whether the `A` `store` keeps under `uuid` is shed.
fn is_shed<A: Asset>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read_recovered().is_shed(&uuid)
}

/// Puts `value` back under the shed `uuid` of `store`'s `Assets<A>`; gives it back when it is no `A`.
fn restore<A: Asset>(
    store: &AssetStore,
    uuid: AssetUUID,
    value: Box<dyn Any + Send>,
) -> Result<bool, Box<dyn Any + Send>> {
    let value = value.downcast::<A>()?;
    Ok(store
        .store::<A>()
        .write_recovered()
        .restore(uuid, AssetHandle::new(*value)))
}

/// Adds to `out` what `reader` learned of `store`'s `Assets<A>` since its last read.
///
/// After a resync only `resynced` is set: the reader reads the whole store itself.
fn follow<A: Asset>(store: &AssetStore, reader: &'static str, out: &mut Followed) {
    let assets = store.store::<A>();
    let assets = assets.read_recovered();
    match assets.arrivals(reader) {
        ArrivalsRead::Resync => out.resynced = true,
        ArrivalsRead::Since(arrivals) => {
            for arrival in arrivals {
                match arrival.kind {
                    ArrivalKind::Landed | ArrivalKind::Replaced => {
                        if let Some(value) = assets.get(&arrival.uuid) {
                            value.dependencies(&mut out.dependencies);
                        }
                    }
                    ArrivalKind::Gone => out.gone.push(arrival.uuid),
                    // The value is the same: nothing new is named, nothing went.
                    ArrivalKind::Shed | ArrivalKind::Restored => {}
                }
            }
        }
    }
}

/// Appends to `out` each uuid whose `A` landed, was replaced or went since `reader` last read; returns whether it resyncs.
///
/// A copy shed or restored keeps its value: it is no change.
fn changed_since<A: Asset>(
    store: &AssetStore,
    reader: &'static str,
    out: &mut Vec<AssetUUID>,
) -> bool {
    let assets = store.store::<A>();
    let assets = assets.read_recovered();
    match assets.arrivals(reader) {
        ArrivalsRead::Resync => true,
        ArrivalsRead::Since(arrivals) => {
            out.extend(
                arrivals
                    .into_iter()
                    .filter(|arrival| {
                        !matches!(arrival.kind, ArrivalKind::Shed | ArrivalKind::Restored)
                    })
                    .map(|arrival| arrival.uuid),
            );
            false
        }
    }
}

/// Appends to `out` every asset the `A`s `store` holds name.
fn stored_dependencies<A: Asset>(store: &AssetStore, out: &mut Vec<NamedAsset>) {
    let assets = store.store::<A>();
    let assets = assets.read_recovered();
    for uuid in assets.keys() {
        if let Some(value) = assets.get(&uuid) {
            value.dependencies(out);
        }
    }
    for uuid in assets.shed_keys() {
        out.extend_from_slice(assets.shed_dependencies(&uuid).unwrap_or_default());
    }
}

/// Appends to `out` every asset the `A` `store` holds under `uuid` names.
///
/// A shed copy names what it named when it was shed.
fn dependencies_of<A: Asset>(store: &AssetStore, uuid: AssetUUID, out: &mut Vec<NamedAsset>) {
    let assets = store.store::<A>();
    let assets = assets.read_recovered();
    match assets.get(&uuid) {
        Some(value) => value.dependencies(out),
        None => out.extend_from_slice(assets.shed_dependencies(&uuid).unwrap_or_default()),
    }
}

inventory::collect!(AssetValueRegistration);

inventory::submit!(AssetValueRegistration::of::<Mesh>());
inventory::submit!(AssetValueRegistration::of::<Box<dyn Material>>());
inventory::submit!(AssetValueRegistration::of::<CpuTexture>());
inventory::submit!(AssetValueRegistration::of::<Font>());

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, StandardMaterial};
    use khora_core::renderer::api::gpu_scene::create_cube;

    use super::*;

    /// The reader the tests follow a store as.
    const READER: &str = "value_registration_tests";

    /// Returns what `READER` learned of `registration`'s kind in `store` since its last read.
    fn followed(registration: &AssetValueRegistration, store: &AssetStore) -> Followed {
        let mut out = Followed::default();
        (registration.follow)(store, READER, &mut out);
        out
    }

    /// A binding names the value type's own kind and type.
    #[test]
    fn a_binding_names_its_value_type_and_kind() {
        let binding = AssetValueRegistration::of::<Mesh>();
        assert_eq!(binding.kind, kinds::MESH);
        assert_eq!((binding.value)(), TypeId::of::<Mesh>());
    }

    /// A binding puts a value of its kind into the store, gives a value of
    /// another type back, and follows what landed and went.
    #[test]
    fn a_value_registration_inserts_and_follows_its_kind() {
        let store = AssetStore::new();
        let meshes = AssetValueRegistration::of::<Mesh>();
        let cube = AssetUUID::new_v5("meshes/cube.obj");

        let landed = (meshes.insert)(&store, cube, Box::new(create_cube(1.0)));
        assert!(landed.is_ok(), "a boxed mesh goes into the store");
        assert!(
            store.store::<Mesh>().read().unwrap().contains(&cube),
            "it lands in Assets<Mesh>"
        );
        assert!((meshes.holds)(&store, cube), "the binding sees the copy");

        let stray = AssetUUID::new_v5("meshes/stray.obj");
        let given_back = (meshes.insert)(&store, stray, Box::new(7_u32))
            .expect_err("a value of another type is refused");
        assert_eq!(
            given_back.downcast_ref::<u32>(),
            Some(&7),
            "given back as it was"
        );
        assert!(!(meshes.holds)(&store, stray), "nothing landed for it");

        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        assert!(
            followed(&materials, &store).resynced,
            "a new reader reads the whole store"
        );
        let base = AssetUUID::new_v5("textures/base.png");
        let normal = AssetUUID::new_v5("textures/normal.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let material: Box<dyn Material> = Box::new(StandardMaterial {
            base_color_texture: Some(base),
            normal_map: Some(normal),
            ..Default::default()
        });
        assert!((materials.insert)(&store, brick, Box::new(material)).is_ok());
        assert_eq!(
            followed(&materials, &store),
            Followed {
                dependencies: vec![
                    NamedAsset::asset(base, kinds::TEXTURE),
                    NamedAsset::asset(normal, kinds::TEXTURE),
                ],
                gone: Vec::new(),
                resynced: false,
            },
            "a landed material names its textures"
        );

        (materials.remove)(&store, brick);
        assert!(!(materials.holds)(&store, brick), "the copy went");
        assert_eq!(
            followed(&materials, &store),
            Followed {
                dependencies: Vec::new(),
                gone: vec![brick],
                resynced: false,
            },
            "a removed copy is followed as gone"
        );
    }

    /// Every bound kind is found by its name and by its value type, the two
    /// lookups agreeing; a kind or a type with no binding finds none.
    #[test]
    fn a_kind_is_found_by_name_and_by_value() {
        for registration in inventory::iter::<AssetValueRegistration> {
            let value = (registration.value)();
            let by_kind = AssetValueRegistration::of_kind(registration.kind)
                .unwrap_or_else(|| panic!("`{}` is found by name", registration.kind));
            let by_value = AssetValueRegistration::of_value(value)
                .unwrap_or_else(|| panic!("`{}` is found by value", registration.kind));
            assert_eq!(by_kind.kind, registration.kind);
            assert_eq!((by_kind.value)(), value, "`{}` by name", registration.kind);
            assert_eq!(
                by_value.kind, registration.kind,
                "`{}` by value",
                registration.kind
            );
        }
        let mesh = AssetValueRegistration::of_kind(kinds::MESH).expect("a mesh is bound");
        assert_eq!((mesh.value)(), TypeId::of::<Mesh>());
        assert_eq!(
            AssetValueRegistration::of_value(TypeId::of::<Mesh>()).map(|binding| binding.kind),
            Some(kinds::MESH)
        );

        assert!(
            AssetValueRegistration::of_kind(AssetKind::__declare("no_such_kind")).is_none(),
            "an unknown name"
        );
        assert!(
            AssetValueRegistration::of_kind(kinds::SCENE).is_none(),
            "a kind whose values have no type"
        );
        assert!(
            AssetValueRegistration::of_value(TypeId::of::<u32>()).is_none(),
            "a type no kind binds"
        );
    }

    /// A binding lists the uuid of every copy of its kind a store holds, and
    /// nothing of another kind or of a copy removed.
    #[test]
    fn a_binding_lists_the_copies_a_store_holds() {
        let store = AssetStore::new();
        let meshes = AssetValueRegistration::of::<Mesh>();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let cube = AssetUUID::new_v5("meshes/cube.obj");
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        assert!((meshes.insert)(&store, cube, Box::new(create_cube(1.0))).is_ok());
        assert!((meshes.insert)(&store, rock, Box::new(create_cube(2.0))).is_ok());
        let material: Box<dyn Material> = Box::new(StandardMaterial::default());
        assert!((materials.insert)(&store, brick, Box::new(material)).is_ok());

        let mut held = (meshes.stored)(&store);
        held.sort();
        let mut expected = vec![cube, rock];
        expected.sort();
        assert_eq!(held, expected, "both meshes, not the material");

        (meshes.remove)(&store, rock);
        assert_eq!(
            (meshes.stored)(&store),
            vec![cube],
            "a removed copy is not listed"
        );
        assert_eq!((materials.stored)(&store), vec![brick]);
        assert!(
            (AssetValueRegistration::of::<CpuTexture>().stored)(&store).is_empty(),
            "a kind the store holds nothing of lists nothing"
        );
    }

    /// A value replaced under its uuid is followed by what the new value names.
    #[test]
    fn a_replaced_value_is_followed_by_what_it_names() {
        let store = AssetStore::new();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let old_texture = AssetUUID::new_v5("textures/old.png");
        let new_texture = AssetUUID::new_v5("textures/new.png");
        let naming = |texture| -> Box<dyn Material> {
            Box::new(StandardMaterial {
                base_color_texture: Some(texture),
                ..Default::default()
            })
        };
        assert!((materials.insert)(&store, brick, Box::new(naming(old_texture))).is_ok());
        let _ = followed(&materials, &store);

        assert!((materials.insert)(&store, brick, Box::new(naming(new_texture))).is_ok());
        assert_eq!(
            followed(&materials, &store),
            Followed {
                dependencies: vec![NamedAsset::asset(new_texture, kinds::TEXTURE)],
                gone: Vec::new(),
                resynced: false,
            },
            "the replacing material names its texture"
        );
    }

    /// A kind lists what every value of it a store holds names: a stored
    /// material's textures, as project assets; a kind naming nothing lists nothing.
    #[test]
    fn a_kind_lists_what_its_stored_values_name() {
        let store = AssetStore::new();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let base = AssetUUID::new_v5("textures/base.png");
        let normal = AssetUUID::new_v5("textures/normal.png");
        let roof = AssetUUID::new_v5("textures/roof.png");
        let naming = |base_color, normal_map| -> Box<dyn Material> {
            Box::new(StandardMaterial {
                base_color_texture: Some(base_color),
                normal_map,
                ..Default::default()
            })
        };
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let tile = AssetUUID::new_v5("materials/tile.kmat");
        assert!((materials.insert)(&store, brick, Box::new(naming(base, Some(normal)))).is_ok());
        assert!((materials.insert)(&store, tile, Box::new(naming(roof, None))).is_ok());

        let mut named = Vec::new();
        (materials.stored_dependencies)(&store, &mut named);
        let named: std::collections::HashSet<NamedAsset> = named.into_iter().collect();
        assert_eq!(
            named,
            std::collections::HashSet::from([
                NamedAsset::asset(base, kinds::TEXTURE),
                NamedAsset::asset(normal, kinds::TEXTURE),
                NamedAsset::asset(roof, kinds::TEXTURE),
            ]),
            "every stored material's textures"
        );

        let meshes = AssetValueRegistration::of::<Mesh>();
        assert!((meshes.insert)(&store, brick, Box::new(create_cube(1.0))).is_ok());
        let mut none = Vec::new();
        (meshes.stored_dependencies)(&store, &mut none);
        assert!(none.is_empty(), "a mesh names nothing: {none:?}");
    }

    /// A binding lists what the one copy a store holds under a uuid names: a
    /// material's textures; a mesh, nothing; a uuid the store does not hold, nothing.
    #[test]
    fn a_binding_lists_what_one_stored_copy_names() {
        let store = AssetStore::new();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let base = AssetUUID::new_v5("textures/base.png");
        let normal = AssetUUID::new_v5("textures/normal.png");
        let roof = AssetUUID::new_v5("textures/roof.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let tile = AssetUUID::new_v5("materials/tile.kmat");
        let naming = |base_color, normal_map| -> Box<dyn Material> {
            Box::new(StandardMaterial {
                base_color_texture: Some(base_color),
                normal_map,
                ..Default::default()
            })
        };
        assert!((materials.insert)(&store, brick, Box::new(naming(base, Some(normal)))).is_ok());
        assert!((materials.insert)(&store, tile, Box::new(naming(roof, None))).is_ok());

        let mut named = Vec::new();
        (materials.dependencies_of)(&store, brick, &mut named);
        let named: std::collections::HashSet<NamedAsset> = named.into_iter().collect();
        assert_eq!(
            named,
            std::collections::HashSet::from([
                NamedAsset::asset(base, kinds::TEXTURE),
                NamedAsset::asset(normal, kinds::TEXTURE),
            ]),
            "the textures of that one material, not of the other stored beside it"
        );

        let meshes = AssetValueRegistration::of::<Mesh>();
        let cube = AssetUUID::new_v5("meshes/cube.obj");
        assert!((meshes.insert)(&store, cube, Box::new(create_cube(1.0))).is_ok());
        let mut of_mesh = Vec::new();
        (meshes.dependencies_of)(&store, cube, &mut of_mesh);
        assert!(of_mesh.is_empty(), "a mesh names nothing: {of_mesh:?}");

        let mut of_absent = Vec::new();
        (materials.dependencies_of)(&store, cube, &mut of_absent);
        assert!(
            of_absent.is_empty(),
            "the store holds no material under that uuid: {of_absent:?}"
        );
    }

    /// Returns a material naming `texture` as its base colour.
    fn coloured_with(texture: AssetUUID) -> Box<dyn Material> {
        Box::new(StandardMaterial {
            base_color_texture: Some(texture),
            ..Default::default()
        })
    }

    /// **A binding sheds and restores a value of its kind.**
    ///
    /// Shed, the store holds no copy of it and knows it shed; restored with a
    /// value of its kind, it holds it again. A value of another type is given
    /// back, and a uuid not shed is restored with nothing.
    #[test]
    fn a_binding_sheds_and_restores_a_value_of_its_kind() {
        let store = AssetStore::new();
        let meshes = AssetValueRegistration::of::<Mesh>();
        let cube = AssetUUID::new_v5("meshes/cube.obj");
        let stray = AssetUUID::new_v5("meshes/stray.obj");
        assert!((meshes.insert)(&store, cube, Box::new(create_cube(1.0))).is_ok());

        assert!((meshes.shed)(&store, cube), "a held mesh is shed");
        assert!((meshes.is_shed)(&store, cube));
        assert!(!(meshes.holds)(&store, cube), "no copy is held");
        assert!(!(meshes.shed)(&store, stray), "a uuid not held is not shed");

        let given_back = (meshes.restore)(&store, cube, Box::new(7_u32))
            .expect_err("a value of another type is refused");
        assert_eq!(given_back.downcast_ref::<u32>(), Some(&7));
        assert!((meshes.is_shed)(&store, cube), "still shed");

        assert_eq!(
            (meshes.restore)(&store, cube, Box::new(create_cube(1.0))).ok(),
            Some(true),
            "a shed mesh is restored"
        );
        assert!((meshes.holds)(&store, cube) && !(meshes.is_shed)(&store, cube));
        assert_eq!(
            (meshes.restore)(&store, stray, Box::new(create_cube(1.0))).ok(),
            Some(false),
            "a uuid not shed is not restored"
        );
        assert!(!(meshes.holds)(&store, stray), "nothing landed for it");
    }

    /// **A shed value still names what it names.**
    ///
    /// The material's bytes are dropped; what it names stays listed, by the
    /// copy's uuid and among the kind's stored values, so what it names stays named.
    #[test]
    fn a_shed_value_still_names_what_it_names() {
        let store = AssetStore::new();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let base = AssetUUID::new_v5("textures/base.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        assert!((materials.insert)(&store, brick, Box::new(coloured_with(base))).is_ok());

        assert!(
            (materials.shed)(&store, brick),
            "the premise: the material is shed"
        );

        let mut of_brick = Vec::new();
        (materials.dependencies_of)(&store, brick, &mut of_brick);
        assert_eq!(of_brick, vec![NamedAsset::asset(base, kinds::TEXTURE)]);
        let mut stored = Vec::new();
        (materials.stored_dependencies)(&store, &mut stored);
        assert_eq!(stored, vec![NamedAsset::asset(base, kinds::TEXTURE)]);
    }

    /// **A shed copy is among the copies a store holds of its kind.**
    ///
    /// It is held with no bytes, so whoever frees what nothing names sees it.
    #[test]
    fn a_shed_copy_is_listed_among_the_stored() {
        let store = AssetStore::new();
        let meshes = AssetValueRegistration::of::<Mesh>();
        let cube = AssetUUID::new_v5("meshes/cube.obj");
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        assert!((meshes.insert)(&store, cube, Box::new(create_cube(1.0))).is_ok());
        assert!((meshes.insert)(&store, rock, Box::new(create_cube(2.0))).is_ok());

        assert!((meshes.shed)(&store, rock));

        let mut listed = (meshes.stored)(&store);
        listed.sort();
        let mut expected = vec![cube, rock];
        expected.sort();
        assert_eq!(listed, expected, "the held mesh and the shed one");
    }

    /// **A reader follows a shed and a restore as nothing new.**
    ///
    /// Neither is gone, and neither names anything the landing did not name.
    #[test]
    fn a_reader_follows_a_shed_and_a_restore_as_nothing_new() {
        let store = AssetStore::new();
        let materials = AssetValueRegistration::of::<Box<dyn Material>>();
        let base = AssetUUID::new_v5("textures/base.png");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        assert!((materials.insert)(&store, brick, Box::new(coloured_with(base))).is_ok());
        let _ = followed(&materials, &store);

        assert!((materials.shed)(&store, brick));
        assert_eq!(followed(&materials, &store), Followed::default(), "shed");

        assert_eq!(
            (materials.restore)(&store, brick, Box::new(coloured_with(base))).ok(),
            Some(true)
        );
        assert_eq!(
            followed(&materials, &store),
            Followed::default(),
            "restored"
        );
    }
}
