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

//! A game's own kind, which the editor holds no code for: what a drop of
//! one does comes of its reference component alone.

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::khora_core::asset::{
    Asset, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::prelude::ecs::{GlobalTransform, Name, Parent, Transform};
use khora_sdk::GameWorld;

use super::super::{editor_for, Assign, Open, Place};
use super::{indexed_kind, queued, target};
use crate::commands::{assign_queued_assets, place_queued_assets};
use crate::tests::gltf_fixture::GltfProject;

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind, its files `.loot`.
    pub const LOOT = "loot"
);

/// A value of [`LOOT`].
pub(crate) struct Loot;

impl Stored for Loot {}

impl Asset for Loot {
    const KIND: AssetKind = LOOT;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _: &mut Vec<NamedAsset>) {}
}

khora_sdk::khora_data::register_asset_ref!(
    Loot,
    domain = Script,
    default = AssetRef::<Loot>::Asset(AssetUUID::default()),
);

const GOLD: &str = "loot/gold.loot";

/// Whether `world`'s `entity` references the loot `uuid` as an asset of the project.
fn holds_loot(
    world: &GameWorld,
    entity: khora_sdk::prelude::ecs::EntityId,
    uuid: AssetUUID,
) -> bool {
    matches!(
        world.get_component::<AssetRef<Loot>>(entity),
        Some(AssetRef::Asset(held)) if *held == uuid
    )
}

/// **A game's kind whose reference is a component is placed and assigned
/// with no editor code**: with no `AssetKindEditor` of its own, a loot
/// opens externally, is given to an entity as `AssetRef<Loot>::Asset`, and
/// placed into the scene as a new entity holding it at the drop point.
#[test]
fn a_game_kind_with_a_reference_component_attaches_with_no_editor_code() {
    let project = GltfProject::with("game-kind-loot", &[(GOLD, "gold")]);
    let gold = project.uuid(GOLD);
    assert_eq!(
        indexed_kind(&project, gold),
        Some(LOOT),
        "the premise: the index lists a loot"
    );
    let editor = editor_for(LOOT);
    assert_eq!(editor.open, Open::External);
    assert!(
        matches!(editor.place, Some(Place::Spawn)),
        "a loot is spawned into the scene"
    );
    assert!(
        matches!(editor.assign, Some(Assign::Attach)),
        "a loot is attached to an entity"
    );

    let mut world = GameWorld::new();
    let chest = target(&mut world);
    let state = queued(vec![EditorRequest::AssignAsset {
        asset: gold,
        entity: chest,
    }]);
    assign_queued_assets(Some(&project.vfs), &mut world, &state);
    assert!(
        holds_loot(&world, chest, gold),
        "the entity it was dropped on holds the loot"
    );

    let state = queued(vec![EditorRequest::PlaceAsset {
        asset: gold,
        point: [4.0, 0.0, -2.0],
        parent: None,
    }]);
    place_queued_assets(Some(&project.vfs), &mut world, &state);
    let placed: Vec<_> = world
        .iter_entities()
        .filter(|entity| *entity != chest && holds_loot(&world, *entity, gold))
        .collect();
    assert_eq!(placed.len(), 1, "one new entity holds the loot: {placed:?}");
    let entity = placed[0];
    let at = world
        .get_component::<Transform>(entity)
        .expect("the new entity is placed")
        .translation;
    assert_eq!([at.x, at.y, at.z], [4.0, 0.0, -2.0], "placed where dropped");
    assert!(
        world.get_component::<GlobalTransform>(entity).is_some()
            && world.get_component::<Name>(entity).is_some(),
        "the new entity has a global transform and a name"
    );
}

/// **A kind no editor declares and no component references opens
/// externally and drops nothing**: neither placed nor assigned.
#[test]
fn a_kind_no_editor_declares_opens_externally_and_drops_nothing() {
    let undeclared = AssetKind::__declare("xyz");

    let editor = editor_for(undeclared);

    assert_eq!(editor.kind, undeclared);
    assert_eq!(editor.open, Open::External);
    assert!(editor.place.is_none(), "it places {:?}", editor.place);
    assert!(editor.assign.is_none(), "it assigns {:?}", editor.assign);
}

/// **A game's kind placed on a row hangs under it, authored and selected**,
/// as a mesh placed there does: it is saved with the scene and is what the
/// user goes on with.
#[test]
fn a_game_kind_placed_on_a_row_hangs_under_it_authored_and_selected() {
    let project = GltfProject::with("game-kind-loot-on-a-row", &[(GOLD, "gold")]);
    let gold = project.uuid(GOLD);
    let mut world = GameWorld::new();
    let shelf = target(&mut world);
    let state = queued(vec![EditorRequest::PlaceAsset {
        asset: gold,
        point: [1.0, 2.0, 3.0],
        parent: Some(shelf),
    }]);

    place_queued_assets(Some(&project.vfs), &mut world, &state);

    let placed: Vec<_> = (world.iter_entities())
        .filter(|entity| holds_loot(&world, *entity, gold))
        .collect();
    assert_eq!(placed.len(), 1, "one new entity holds the loot: {placed:?}");
    let entity = placed[0];
    assert_eq!(
        world.get_component::<Parent>(entity).map(|parent| parent.0),
        Some(shelf),
        "it hangs under the row it was dropped on"
    );
    let id = world.inner_world().persistent_id(entity);
    assert!(
        id.is_some_and(|id| !id.is_created()),
        "it is authored, saved with the scene: {id:?}"
    );
    let selection = state.lock().expect("the editor state").selection.clone();
    assert!(
        selection.len() == 1 && selection.contains(&entity),
        "it alone is selected: {selection:?}"
    );
}

/// **A loot given to an entity holding one replaces it**: the entity holds
/// the last one given, never two references nor the first.
#[test]
fn assigning_a_game_kind_again_replaces_the_one_held() {
    const SILVER: &str = "loot/silver.loot";
    let project = GltfProject::with(
        "game-kind-loot-replaced",
        &[(GOLD, "gold"), (SILVER, "silver")],
    );
    let (gold, silver) = (project.uuid(GOLD), project.uuid(SILVER));
    let mut world = GameWorld::new();
    let chest = target(&mut world);
    let state = queued(vec![
        EditorRequest::AssignAsset {
            asset: gold,
            entity: chest,
        },
        EditorRequest::AssignAsset {
            asset: silver,
            entity: chest,
        },
    ]);

    assign_queued_assets(Some(&project.vfs), &mut world, &state);

    assert!(
        holds_loot(&world, chest, silver),
        "the entity holds the loot given last: {:?}",
        world
            .get_component::<AssetRef<Loot>>(chest)
            .map(AssetRef::uuid)
    );
}

/// **A loot given to an entity gone by the time the request runs gives
/// nothing**: no entity holds it, and none is made for it.
#[test]
fn assigning_a_game_kind_to_an_entity_gone_gives_nothing() {
    let project = GltfProject::with("game-kind-loot-to-a-gone-entity", &[(GOLD, "gold")]);
    let gold = project.uuid(GOLD);
    let mut world = GameWorld::new();
    let chest = target(&mut world);
    let state = queued(vec![EditorRequest::AssignAsset {
        asset: gold,
        entity: chest,
    }]);
    world.despawn(chest);
    let before = world.iter_entities().count();

    assign_queued_assets(Some(&project.vfs), &mut world, &state);

    let holders: Vec<_> = (world.iter_entities())
        .filter(|entity| holds_loot(&world, *entity, gold))
        .collect();
    assert!(holders.is_empty(), "the loot went to {holders:?}");
    assert_eq!(world.iter_entities().count(), before, "no entity is made");
}
