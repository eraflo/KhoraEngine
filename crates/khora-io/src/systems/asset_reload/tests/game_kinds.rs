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

//! A kind a game registers: its value type, decoder and a component naming it,
//! reloaded like the engine's own kinds.

use khora_core::asset::{Asset, AssetKind, NamedAsset, NoLocalSource};
use khora_data::assets::{AssetReferenceRegistration, AssetValueRegistration};
use khora_data::ecs::{Component, SemanticDomain};

use super::*;
use crate::asset::{AssetDecoder, DecoderRegistration};

khora_core::register_asset_kind!(
    /// Loot tables a game declares (`*.kloottable`), read as their text.
    const LOOT_TABLE = "kloottable"
);

/// What a loot table file holds once read: its text after the `loot:` head.
#[derive(Debug, Clone, PartialEq)]
struct LootTable {
    drops: String,
}

impl Stored for LootTable {}

impl Asset for LootTable {
    const KIND: AssetKind = LOOT_TABLE;
    type LocalSource = NoLocalSource;

    /// A loot table needs no other asset.
    fn dependencies(&self, _: &mut Vec<NamedAsset>) {}
}

inventory::submit!(AssetValueRegistration::of::<LootTable>());

/// Reads a `loot:` file into a [`LootTable`].
#[derive(Clone, Default)]
struct LootTableDecoder;

impl AssetDecoder<LootTable> for LootTableDecoder {
    fn sniff(&self, head: &[u8]) -> bool {
        head.starts_with(b"loot:")
    }

    fn limits(&self, trust: crate::trust::Trust) -> crate::trust::Limits {
        crate::trust::Limits::of(crate::trust::FileKind::Text, trust)
    }

    fn load(
        &self,
        bytes: &[u8],
    ) -> Result<LootTable, Box<dyn std::error::Error + Send + Sync + 'static>> {
        let text = std::str::from_utf8(bytes)?;
        let drops = text.strip_prefix("loot:").ok_or("no `loot:` head")?;
        Ok(LootTable {
            drops: drops.to_owned(),
        })
    }
}

inventory::submit! {
    DecoderRegistration {
        kind: LOOT_TABLE,
        register: |svc| {
            svc.register_decoder::<LootTable>(LOOT_TABLE.name(), LootTableDecoder);
        },
        dependencies_of: None,
    }
}

/// A chest: the loot table it drops from, held in a field.
#[derive(Debug, Clone, serde::Serialize)]
struct Chest {
    loot: AssetRef<LootTable>,
}

impl Component for Chest {}

/// Says the component's saved form names assets: it holds references.
fn names_assets() -> bool {
    true
}

inventory::submit! {
    AssetReferenceRegistration::component::<Chest>("Chest", names_assets)
}

/// What the store's copy of the loot table `uuid` drops, if it holds one.
fn stored_drops(project: &Project, uuid: &AssetUUID) -> Option<String> {
    project
        .store
        .store::<LootTable>()
        .read()
        .unwrap()
        .get(uuid)
        .map(|table| table.drops.clone())
}

/// A loot table a chest names is replaced in the store when its file changes,
/// and dropped from it when its file goes.
#[test]
fn an_asset_of_a_kind_a_game_registers_is_reloaded() {
    let path = "loot/chest.kloottable";
    let table = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, b"loot:gold".to_vec())]);
    let mut world = World::new();
    world.register_component::<Chest>(SemanticDomain::Spatial);
    world.spawn(Chest {
        loot: AssetRef::Asset(table),
    });
    project.tick(&mut world);
    assert_eq!(
        stored_drops(&project, &table).as_deref(),
        Some("gold"),
        "the premise: the table the chest names landed"
    );
    project.watch::<LootTable>();

    project.write(path, b"loot:silver");
    project.invalidate(&table);
    // The reload alone: the resolver would ask for the table after a change
    // even if the reload did not.
    project.reload_frame(&mut world);
    assert_eq!(project.decode(), 1, "the reload files the changed table");
    project.reload_frame(&mut world);
    assert_eq!(
        stored_drops(&project, &table).as_deref(),
        Some("silver"),
        "the store serves the changed table"
    );
    assert_eq!(
        project.arrived::<LootTable>(&table),
        vec![ArrivalKind::Replaced],
        "replaced once under the same uuid"
    );

    project.remove_and_reindex(path);
    project.invalidate(&table);
    project.reload_frame(&mut world);
    assert_eq!(project.decode(), 0, "a file gone is not decoded");
    assert!(
        stored_drops(&project, &table).is_none(),
        "the table whose file went is dropped"
    );
    assert_eq!(
        project.arrived::<LootTable>(&table),
        vec![ArrivalKind::Gone],
        "gone from the store"
    );
}
