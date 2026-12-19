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

//! Copies leaving the store: a copy nothing names asks for nothing, a named
//! one is asked again alone, and a value nothing names roots no reconcile.

use super::watched_references::{kmat, png, Project};
use super::*;

/// The `.kmat` path of the material a component names.
const WALL: &str = "materials/wall.kmat";
/// The `.kmat` path of a second material a component names.
const ROOF: &str = "materials/roof.kmat";
/// The path of a texture.
const ATTIC: &str = "textures/attic.png";

/// Removes the copy of `A` the store holds under `uuid`, as the eviction frees it.
fn free<A: Stored>(project: &Project, uuid: AssetUUID) {
    project
        .store
        .store::<A>()
        .write()
        .expect("the store's lock")
        .remove(&uuid);
}

/// **A stored copy nothing names leaving the store asks for nothing.**
///
/// A material a component names is served; a texture nothing names is held
/// beside it. The texture freed, the next frame reads no reference, reads no
/// holder whole and asks for nothing.
#[test]
fn freeing_an_unnamed_copy_asks_nothing() {
    let project = Project::new(&[(WALL, kmat(0.5, None)), (ATTIC, png(2, 2))]);
    let wall = AssetUUID::new_v5(WALL);
    let attic = AssetUUID::new_v5(ATTIC);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    project
        .service
        .lock()
        .expect("the service's lock")
        .request::<CpuTexture>(&attic);
    resolve_settled(&mut world, &project.runtime);
    assert!(
        project.stored::<Box<dyn Material>>(&wall).is_some()
            && project.stored::<CpuTexture>(&attic).is_some(),
        "the premise: the material and the texture landed"
    );
    project.frame(&mut world);

    free::<CpuTexture>(&project, attic);

    assert_eq!(
        project.frame(&mut world),
        Resolved::default(),
        "no row read, no reconcile, nothing asked"
    );
    assert_eq!(project.decode(), 0, "no decode is filed");
}

/// **A named copy leaving the store is asked again, alone.**
///
/// Two materials, each named by a component, are served. One is freed: the
/// next frame asks for it alone, without reading every holder, and it lands
/// again.
#[test]
fn a_named_copy_gone_is_asked_again() {
    let project = Project::new(&[(WALL, kmat(0.5, None)), (ROOF, kmat(0.8, None))]);
    let wall = AssetUUID::new_v5(WALL);
    let roof = AssetUUID::new_v5(ROOF);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(roof));
    resolve_settled(&mut world, &project.runtime);
    assert!(
        project.stored::<Box<dyn Material>>(&wall).is_some()
            && project.stored::<Box<dyn Material>>(&roof).is_some(),
        "the premise: both materials landed"
    );
    project.frame(&mut world);

    free::<Box<dyn Material>>(&project, wall);

    let resolved = project.frame(&mut world);
    assert!(
        !resolved.reconciled,
        "a copy gone reads no holder whole: {resolved:?}"
    );
    assert_eq!(resolved.requested, 1, "the gone material alone is asked");
    assert_eq!(project.decode(), 1, "its decode is filed once");
    project.frame(&mut world);
    assert_eq!(
        project.stored_roughness(&wall),
        Some(0.5),
        "the freed material lands again"
    );
    assert_eq!(project.decode(), 0, "and is not asked again");
}

/// **A reconcile roots what the references name, never a stored value nothing names.**
///
/// A material a component names, naming a texture, is served; a material
/// nothing names, naming another texture, is held. Reading every holder
/// asks the named material and its texture, not the texture the unnamed
/// material names.
#[test]
fn a_reconcile_does_not_root_a_stored_value_nothing_names() {
    let door = AssetUUID::new_v5("textures/door.png");
    let attic = AssetUUID::new_v5(ATTIC);
    let project = Project::new(&[
        (WALL, kmat(0.5, Some(door))),
        ("textures/door.png", png(2, 2)),
        (ATTIC, png(2, 2)),
    ]);
    let wall = AssetUUID::new_v5(WALL);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    let stray = AssetUUID::new();
    let unnamed: Box<dyn Material> = Box::new(StandardMaterial {
        base_color_texture: Some(attic),
        ..Default::default()
    });
    project
        .store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the store's lock")
        .insert(stray, AssetHandle::new(unnamed));
    resolve_settled(&mut world, &project.runtime);
    project.frame(&mut world);

    project.invalidate(&AssetUUID::new());
    let resolved = project.frame(&mut world);

    assert!(resolved.reconciled, "the premise: every holder is read");
    assert_eq!(
        resolved.requested, 2,
        "the named material and its texture, not the unnamed material's texture"
    );
}
