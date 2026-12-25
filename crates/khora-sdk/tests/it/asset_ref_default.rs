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

//! The default reference of a kind, built from the names of the module registering it.

use khora_sdk::khora_core::asset::{Asset, AssetKind, NamedAsset, NoLocalSource, Stored};
use khora_sdk::khora_data::assets::AssetValueRegistration;
use khora_sdk::khora_data::ecs::{AssetRef, World};
use khora_sdk::khora_data::scene::ComponentRegistration;
use khora_sdk::prelude::AssetUUID;

khora_sdk::khora_core::register_asset_kind!(
    /// The levels' layouts.
    pub const LAYOUT = "layout"
);

/// The layout a new reference names.
const NAME: &str = "maps/first.layout";

/// Returns the reference `path` is named by.
fn schema(path: &str) -> AssetRef<Layout> {
    AssetRef::Asset(AssetUUID::new_v5(path))
}

/// Where a level's rooms are.
#[derive(Debug, Clone)]
struct Layout;

impl Stored for Layout {}

impl Asset for Layout {
    const KIND: AssetKind = LAYOUT;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

khora_sdk::inventory::submit!(AssetValueRegistration::of::<Layout>());

khora_sdk::khora_data::register_asset_ref!(Layout, domain = Render, default = schema(NAME));

/// **A default is built from its caller's own names.**
///
/// The macro registering the reference declares items of its own; a constant
/// or a function of the caller named as one of them is still the caller's.
#[test]
fn a_default_reference_is_built_from_the_callers_names() {
    let registration = khora_sdk::inventory::iter::<ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_name == "AssetRef<Layout>")
        .expect("it is registered");
    let mut world = World::new();
    let entity = world.spawn(khora_sdk::khora_data::ecs::Name::new("level"));
    (registration.create_default)(&mut world, entity).expect("the entity takes one");

    match world.get::<AssetRef<Layout>>(entity) {
        Some(AssetRef::Asset(uuid)) => assert_eq!(*uuid, AssetUUID::new_v5(NAME)),
        _ => panic!("no asset is named"),
    }
}
