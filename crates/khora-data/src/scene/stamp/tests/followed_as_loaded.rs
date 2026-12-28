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

//! What a follow leaves where a scene's hierarchy crosses its imprints, beside what a load gives.

use khora_core::renderer::api::gpu_scene::Mesh;

use super::*;
use crate::ecs::{AssetRef, Parent};
use crate::scene::expand_reporting;
use crate::scene::record::{ReportEntry, ReportKind};

/// The world `scene` opens as beside the files as they stand, and what its merges said.
fn reopened(running: &Running, scene: &SceneRecord) -> (World, Vec<ReportEntry>) {
    let (expanded, said) = expand_reporting(scene, &*running.shelf).expect("expands");
    (crate::scene::sheet::tests::opened(&expanded), said)
}

/// The scene of `running` as a save writes it.
fn saved(running: &Running) -> SceneRecord {
    collapse(&running.captured(), &running.stamps()).expect("collapses")
}

/// How many entities of `world` are named `name`.
fn named(world: &World, name: &str) -> usize {
    let names = world.query::<&Name>();
    names.filter(|held| held.as_str() == name).count()
}

/// The crate is part of the outermost imprint still: it takes what its stamp gains once.
#[test]
fn an_imprint_whose_holder_was_destroyed_gains_a_part_once() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (middle, in_middle) = running.holding(inner, "crate");
    let middle = running.stamp(middle);
    let (outer, in_outer) = running.holding(middle, "middle");
    let outer = running.stamp(outer);
    let root = running.lay(outer);
    let holder = running.nested_part(root, in_outer);
    let nested = running.nested_part(holder, in_middle);
    assert!(running.world.set_parent(nested, None));
    running.world.despawn_subtree(holder);
    let scene = saved(&running);

    running.edit(inner, with_part(&a_crate(), 3, "handle"));
    running.follow();

    let (loaded, _) = reopened(&running, &scene);
    assert_eq!(named(&loaded, "handle"), 1, "as the scene opens");
    assert_eq!(named(&running.world, "handle"), 1);
}

/// One imprint's move meets where the world hung the other's part: a load gives back one of them.
#[test]
fn a_loop_one_imprint_closes_through_another_is_undone_as_a_load_undoes_it() {
    let mut running = Running::new();
    let stamp = running.stamp(with_part(&a_crate(), 3, "handle"));
    let [a, b] = [running.lay(stamp), running.lay(stamp)];
    let [a2, b2, b3] = [(a, 2), (b, 2), (b, 3)].map(|(r, n)| running.part(r, n));
    assert!(running.world.set_parent(b3, Some(a2)));
    assert!(running.world.set_parent(a2, Some(b2)));
    let scene = saved(&running);
    let newer = edited(&running.shelf.file(stamp), |world| {
        let (lid, handle) = (at(world, 2), at(world, 3));
        assert!(world.set_parent(lid, Some(handle)));
    });

    running.edit(stamp, newer);
    running.follow();

    let (loaded, _) = reopened(&running, &scene);
    let parent = |world: &World, part: EntityId| {
        let part = running.world.persistent_id(part).expect("an id");
        let parent = world.get::<Parent>(world.entity_with_id(part)?)?.0;
        world.persistent_id(parent)
    };
    let hung = |world: &World| [a2, b2, b3].map(|part| parent(world, part));
    assert_eq!(hung(&running.world), hung(&loaded));
}

/// The outer stamp renamed the crate, whose stamp takes the name away: a load says it.
#[test]
fn what_an_outer_stamp_loses_to_an_inner_one_is_reported() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (outer, slot) = running.holding(inner, "painted crate");
    let outer = running.stamp(outer);
    let root = running.lay(outer);
    let nested = running.nested_part(root, slot);
    let scene = saved(&running);

    let nameless = edited(&a_crate(), |world| {
        let root = at(world, 1);
        world.remove_component::<Name>(root).expect("named");
    });
    running.edit(inner, nameless);
    let outcome = running.follow();

    let lost = ReportEntry {
        entity: running.world.persistent_id(nested),
        component: Some("Name".to_owned()),
        path: String::new(),
        kind: ReportKind::RemovedFromScene,
    };
    assert!(running.world.get::<Name>(nested).is_none());
    assert_eq!(reopened(&running, &scene).1, std::slice::from_ref(&lost));
    assert_eq!(outcome.report.entries, [lost]);
    assert_eq!(outcome.about, [root]);
}

/// Following the whole scene at once writes it down as a save does, and loses nothing a save leaves out.
#[test]
fn a_loop_undone_through_the_whole_scene_keeps_a_mesh_made_in_code() {
    let mut running = Running::new();
    let stamp = running.stamp(edited(&with_part(&a_crate(), 3, "handle"), |world| {
        let lid = at(world, 2);
        let mesh = AssetRef::<Mesh>::Asset(AssetUUID::new());
        world.add_component(lid, mesh).expect("it had none");
    }));
    let [a, b] = [running.lay(stamp), running.lay(stamp)];
    let [a2, a3, b2, b3] = [(a, 2), (a, 3), (b, 2), (b, 3)].map(|(r, n)| running.part(r, n));
    assert!(running.world.set_parent(a2, Some(b3)));
    assert!(running.world.set_parent(b2, Some(a3)));
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    assert!(running.world.set_component(a2, made.clone()));

    let newer = edited(&running.shelf.file(stamp), |world| {
        let (lid, handle) = (at(world, 2), at(world, 3));
        assert!(world.set_parent(handle, Some(lid)));
        assert!(world.set_component(lid, AssetRef::<Mesh>::Asset(AssetUUID::new())));
    });
    running.edit(stamp, newer);
    let outcome = running.follow();

    let mut said = outcome.report.entries.iter();
    assert!(said.any(|entry| entry.kind == ReportKind::MergeRefused));
    assert_eq!(running.world.get::<AssetRef<Mesh>>(a2), Some(&made));
}
