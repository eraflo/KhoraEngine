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

//! Live imprints brought to the stamps' edited files.

use khora_core::lane::Staged;
use khora_core::math::Vec3;

use super::*;
use crate::ecs::{Light, Member, Parent};
use crate::scene::record::{ReportEntry, ReportKind};
use crate::tests::zone::zone;

/// The follow, asked for on the frame, read off it, landed at a boundary.
#[test]
fn a_follow_moves_every_imprint_at_once() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let roots = [running.lay(stamp), running.lay(stamp)];
    let lids = roots.map(|root| running.part(root, 2));
    running.rename(lids[0], "painted lid");
    let place = Vec3::new(4.0, 0.0, 0.0);
    running
        .world
        .get_mut::<Transform>(roots[1])
        .expect("placed")
        .translation = place;
    let mut newer = with_part(&renamed(&a_crate(), 2, "new lid"), 3, "handle");
    newer = edited(&newer, |world| {
        let root = at(world, 1);
        world.add_component(root, Light::point()).expect("unlit");
    });

    running.edit(stamp, newer.clone());
    let request = running
        .revisions
        .file_follow(&running.world, running.shelf.clone())
        .expect("a follow is asked for");
    let prepared = std::thread::scope(|scope| {
        let worker = scope.spawn(|| request.prepare());
        worker.join().expect("the worker panicked")
    });
    for lid in lids {
        assert_ne!(running.name(lid), "new lid", "nothing lands before");
    }
    let outcome = prepared.commit(&mut running.world);

    assert_eq!(outcome.followed, [stamp]);
    assert_eq!(outcome.refused, []);
    assert_eq!(running.name(lids[0]), "painted lid", "the world's own");
    assert_eq!(running.name(lids[1]), "new lid");
    for root in roots {
        assert_eq!(running.name(running.part(root, 3)), "handle");
        assert!(running.world.get::<Light>(root).is_some());
        let handle = running.world.get::<Parent>(running.part(root, 3));
        assert_eq!(handle, Some(&Parent(root)));
    }
    let placed = running.world.get::<Transform>(roots[1]).expect("placed");
    assert_eq!(placed.translation, place, "it stands where it stood");
    let both = ReportEntry {
        entity: running.world.persistent_id(lids[0]),
        component: Some("Name".to_owned()),
        path: String::new(),
        kind: ReportKind::BothChanged,
    };
    assert_eq!(outcome.report.entries, [both]);
    assert!(!running.revisions.is_stale(stamp));
    assert_eq!(running.stamps().stamp(stamp), Ok(newer));
    running.asks_for_nothing();
}

/// The part keeps the name the outer stamp gave it, over the inner stamp's new one.
#[test]
fn an_imprint_inside_an_imprint_follows_its_own_stamp() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (holder, nested) = running.holding(inner, "held");
    let outer = running.stamp(holder.clone());
    let (alone, holding) = (running.lay(inner), running.lay(outer));
    let nested = running.nested_part(holding, nested);
    let lid = running.part(nested, 2);
    let newer = renamed(&renamed(&a_crate(), 1, "new crate"), 2, "new lid");

    running.edit(inner, with_part(&newer, 3, "handle"));
    let outcome = running.follow();

    assert_eq!(outcome.followed, [inner]);
    assert_eq!(running.name(alone), "new crate");
    assert_eq!(running.name(nested), "held", "the outer stamp's own");
    assert_eq!(running.name(lid), "new lid");
    assert_eq!(running.name(holding), "holder");
    let handle = running.part(nested, 3);
    assert_eq!(running.name(handle), "handle");
    let member = Member {
        root: nested,
        slot: id(3),
    };
    assert_eq!(running.world.get::<Member>(handle), Some(&member));
    assert_eq!(running.stamps().stamp(outer), Ok(holder));
}

/// Both files changed: the imprints go from one state to the other, never through a mix.
#[test]
fn stamps_changed_together_are_followed_together() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (holder, nested) = running.holding(inner, "held");
    let outer = running.stamp(holder.clone());
    let root = running.lay(outer);

    let newer = edited_holder(&holder, "new holder");
    running
        .shelf
        .write(inner, renamed(&a_crate(), 2, "new lid"));
    running.shelf.write(outer, newer);
    running.revisions.note_changed([inner, outer]);
    let outcome = running.follow();

    let mut followed = outcome.followed;
    followed.sort();
    let mut expected = vec![inner, outer];
    expected.sort();
    assert_eq!(followed, expected);
    assert_eq!(running.name(root), "new holder");
    let nested = running.nested_part(root, nested);
    assert_eq!(running.name(running.part(nested, 2)), "new lid");
}

/// `holder`, a stamp holding a link, with its root renamed.
fn edited_holder(holder: &SceneRecord, name: &str) -> SceneRecord {
    let links = holder.imprints.clone();
    let plain = SceneRecord {
        imprints: Vec::new(),
        ..holder.clone()
    };
    SceneRecord {
        imprints: links,
        ..renamed(&plain, 1, name)
    }
}

/// The world hung the lid elsewhere: it is of the imprint still.
#[test]
fn a_part_moved_out_of_its_imprint_follows() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let shelf = running.world.spawn(Name::new("shelf"));
    let lid = running.part(root, 2);
    assert!(running.world.set_parent(lid, Some(shelf)));

    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    running.follow();

    assert_eq!(running.name(lid), "new lid");
    assert_eq!(running.world.get::<Parent>(lid), Some(&Parent(shelf)));
}

/// The scene saved before the edit, loaded beside the newer stamp, is the world that followed.
#[test]
fn a_world_that_followed_is_the_one_its_scene_loads_as() {
    let mut running = Running::new();
    let stamp = running.stamp(with_part(&a_crate(), 3, "handle"));
    let roots = [(); 3].map(|()| running.lay(stamp));
    let [lid, handle] = [2, 3].map(|n| running.part(roots[0], n));
    running.rename(lid, "painted lid");
    running.world.despawn_subtree(handle);
    let own = running.world.spawn(Name::new("the world's"));
    let lid = running.part(roots[1], 2);
    assert!(running.world.set_parent(own, Some(lid)));
    assert!(running.world.set_parent(roots[2], Some(own)));
    let scene = collapse(&running.captured(), &running.stamps()).expect("collapses");

    let newer = with_part(&renamed(&a_crate(), 2, "new lid"), 4, "hinge");
    running.edit(stamp, newer);
    let outcome = running.follow();

    let (expanded, said) =
        crate::scene::expand_reporting(&scene, &*running.shelf).expect("expands");
    let loaded = crate::scene::sheet::tests::opened(&expanded);
    let loaded = capture_world(&loaded).expect("captures");
    // Roots stand in the order of their slots: compared as a set.
    let sorted = |record: &SceneRecord| {
        let mut children = crate::scene::sheet::tests::children(record);
        children.get_mut(&None).expect("roots").sort();
        SceneRecord {
            entities: crate::scene::sheet::tests::listed(&children),
            ..record.clone()
        }
    };
    crate::scene::sheet::tests::assert_same_world(&sorted(&running.captured()), &sorted(&loaded));
    assert_eq!(outcome.report.entries.len(), said.len());
    for entry in said {
        assert!(outcome.report.entries.contains(&entry), "{entry:?}");
    }
}

/// The way back an undo takes: writing the former file is an edit like any other.
#[test]
fn the_former_file_written_back_brings_the_former_imprints_back() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let roots = [running.lay(stamp), running.lay(stamp)];
    let lid = running.part(roots[0], 2);
    running.rename(lid, "painted lid");
    let former = running.captured();

    running.edit(
        stamp,
        with_part(&renamed(&a_crate(), 1, "new"), 3, "handle"),
    );
    running.follow();
    assert_eq!(running.name(roots[1]), "new");
    running.edit(stamp, a_crate());
    running.follow();

    crate::scene::sheet::tests::assert_same_world(&running.captured(), &former);
    assert!(roots.iter().all(|root| running.world.contains(*root)));
}

/// What the stamp loses goes, and what the world hung under it stays.
#[test]
fn a_part_the_stamp_loses_leaves_what_the_world_hung_there() {
    let mut running = Running::new();
    let stamp = running.stamp(with_part(&a_crate(), 3, "handle"));
    let root = running.lay(stamp);
    assert_eq!(running.children(root), ["lid", "handle"]);
    let handle = running.part(root, 3);
    let own = running.world.spawn(Name::new("the world's"));
    assert!(running.world.set_parent(own, Some(handle)));

    running.edit(stamp, a_crate());
    running.follow();

    assert!(!running.world.contains(handle));
    assert!(running.world.contains(own));
    assert_eq!(running.children(root), ["lid"]);
}

#[test]
fn a_follow_is_asked_only_for_a_stale_stamp_an_imprint_uses() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    running.asks_for_nothing();
    running.lay(stamp);
    running.asks_for_nothing();

    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));

    let under_way = running.prepared().expect("a follow is asked for");
    running.asks_for_nothing();
    let outcome = under_way.commit(&mut running.world);
    assert_eq!(outcome.followed, [stamp]);
    running.asks_for_nothing();
    running.edit(stamp, renamed(&a_crate(), 2, "newer lid"));
    assert_eq!(running.follow().followed, [stamp], "another may be filed");
}

#[test]
fn an_abandoned_follow_leaves_its_stamps_to_another() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));

    running.prepared().expect("a follow is asked for").abandon();

    assert!(running.revisions.is_stale(stamp));
    let lid = running.part(root, 2);
    assert_eq!(running.name(lid), "lid");
    running.follow();
    assert_eq!(running.name(lid), "new lid");
}

/// The second edit is not lost: the file it wrote is followed next.
#[test]
fn a_file_changed_while_a_follow_is_under_way_is_followed_too() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let lid = running.part(root, 2);
    running.edit(stamp, renamed(&a_crate(), 2, "second lid"));
    let prepared = running.prepared().expect("a follow is asked for");

    running.edit(stamp, renamed(&a_crate(), 2, "third lid"));
    prepared.commit(&mut running.world);

    assert!(running.revisions.is_stale(stamp));
    running.follow();
    assert_eq!(running.name(lid), "third lid");
    running.asks_for_nothing();
}

/// A scene saved before the edit keeps it, as a root: following destroys no entity a load keeps.
#[test]
fn what_the_world_hung_under_a_part_that_goes_with_a_destroyed_one_stays() {
    let mut running = Running::new();
    let stamp = running.stamp(with_part(&a_crate(), 3, "handle"));
    let root = running.lay(stamp);
    let (lid, handle) = (running.part(root, 2), running.part(root, 3));
    running.world.despawn_subtree(lid);
    let own = running.world.spawn(Name::new("the world's"));
    assert!(running.world.set_parent(own, Some(handle)));
    let scene = collapse(&running.captured(), &running.stamps()).expect("collapses");
    let own_id = running.world.persistent_id(own).expect("an id");

    let newer = edited(&running.shelf.file(stamp), |world| {
        let (lid, handle) = (at(world, 2), at(world, 3));
        assert!(world.set_parent(handle, Some(lid)));
    });
    running.edit(stamp, newer);
    running.follow();

    let loaded = crate::scene::expand(&scene, &*running.shelf).expect("expands");
    let loaded = crate::scene::sheet::tests::opened(&loaded);
    assert!(loaded.entity_with_id(own_id).is_some(), "a load keeps it");
    assert!(!running.world.contains(handle), "it goes with the lid");
    assert!(running.world.contains(own), "a follow destroys it");
}

/// Neither imprint alone closes a loop: the stamp's move and the world's do together.
#[test]
fn a_loop_two_imprints_close_together_is_undone_as_a_load_undoes_it() {
    let mut running = Running::new();
    let stamp = running.stamp(with_part(&a_crate(), 3, "handle"));
    let [a, b] = [running.lay(stamp), running.lay(stamp)];
    let [a2, a3, b2, b3] = [(a, 2), (a, 3), (b, 2), (b, 3)].map(|(r, n)| running.part(r, n));
    assert!(running.world.set_parent(a2, Some(b3)));
    assert!(running.world.set_parent(b2, Some(a3)));
    let scene = collapse(&running.captured(), &running.stamps()).expect("collapses");
    let newer = edited(&running.shelf.file(stamp), |world| {
        let (lid, handle) = (at(world, 2), at(world, 3));
        assert!(world.set_parent(handle, Some(lid)));
    });

    running.edit(stamp, newer);
    let outcome = running.follow();

    let (loaded, said) = crate::scene::expand_reporting(&scene, &*running.shelf).expect("expands");
    let loaded = crate::scene::sheet::tests::opened(&loaded);
    let parent = |world: &World, part: EntityId| {
        let part = running.world.persistent_id(part).expect("an id");
        let parent = world.get::<Parent>(world.entity_with_id(part)?)?.0;
        world.persistent_id(parent)
    };
    for part in [a2, a3, b2, b3] {
        assert_eq!(
            parent(&running.world, part),
            parent(&loaded, part),
            "{part:?}, load said {said:?}, follow {:?}",
            outcome.report.entries
        );
    }
}

/// The imprint's root hangs from its own lid, before the hinge the stamp gives the lid.
#[test]
fn a_gained_part_comes_after_the_imprint_root_hung_there() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let lid = running.part(root, 2);
    assert!(running.world.set_parent(lid, None));
    assert!(running.world.set_parent(root, Some(lid)));
    let scene = collapse(&running.captured(), &running.stamps()).expect("collapses");
    let newer = edited(&a_crate(), |world| {
        let lid = at(world, 2);
        let hinge = place(world, 4, Name::new("hinge"));
        assert!(world.set_parent(hinge, Some(lid)));
    });

    running.edit(stamp, newer);
    running.follow();

    let loaded = crate::scene::expand(&scene, &*running.shelf).expect("expands");
    let under = crate::scene::sheet::tests::children(&loaded);
    let parts = [root, running.part(root, 4)];
    let parts = parts.map(|part| running.world.persistent_id(part).expect("an id"));
    let lid_id = running.world.persistent_id(lid);
    assert_eq!(under[&lid_id], parts, "as the scene opens");
    assert_eq!(running.children(lid), ["crate", "hinge"]);
}

/// A part the stamp gained lands where its imprint is, whatever zone is active then.
#[test]
fn a_part_an_imprint_gains_is_of_its_zone() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let zones = [Some(zone(1)), Some(zone(2)), None];
    let roots = zones.map(|zone| {
        running.world.set_active_zone(zone);
        running.lay(stamp)
    });
    running.world.set_active_zone(Some(zone(2)));

    running.edit(stamp, with_part(&a_crate(), 3, "handle"));
    let prepared = running.prepared().expect("a follow is asked for");
    let outcome = prepared.commit(&mut running.world);

    assert_eq!(outcome.followed, [stamp]);
    let of = |part| roots.map(|root| running.world.zone_of(running.part(root, part)));
    assert_eq!(of(3), zones, "the handle gained");
    assert_eq!(of(2), zones, "the lid kept");
    assert_eq!(running.world.active_zone(), Some(zone(2)));
}
