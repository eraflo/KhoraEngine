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

//! Imprints that follow their stamp while a part the game set apart is away with its zone.

use super::*;
use crate::ecs::{DetachedZone, Member};
use crate::scene::stamp::ReportKind;
use crate::tests::zone::zone;

/// Returns a crate with a lid, 2, and a hinge, 3.
fn hinged() -> SceneRecord {
    with_part(&a_crate(), 3, "hinge")
}

/// Lays an imprint of `record`; sets its lid apart in a zone, taken out if `is_away`.
fn lid_apart(record: SceneRecord, is_away: bool) -> (Running, AssetUUID, EntityId, Taken) {
    let mut running = Running::new();
    let stamp = running.stamp(record);
    let root = running.lay(stamp);
    let lid = running.part(root, 2);
    assert!(running.world.set_parent(lid, None));
    assert!(running.world.move_to_zone(lid, Some(zone(1))));
    let out = is_away.then(|| running.world.take_zone_out(zone(1)));
    assert_eq!(running.world.is_asleep(lid), is_away);
    (running, stamp, root, out)
}

/// The zone of a lid set apart, once taken out.
type Taken = Option<DetachedZone>;

/// **A part its author hangs under one asleep lives on**: asleep is not destroyed.
#[test]
fn a_part_hung_under_one_asleep_is_not_destroyed() {
    for is_away in [false, true] {
        let (mut running, stamp, root, _out) = lid_apart(hinged(), is_away);
        let hinge = running.part(root, 3);

        let moved = edited(&hinged(), |world| {
            let [lid, hinge] = [2, 3].map(|n| at(world, n));
            assert!(world.set_parent(hinge, Some(lid)));
        });
        running.edit(stamp, moved);
        let outcome = running.follow();

        assert_eq!(outcome.refused, []);
        assert!(running.world.contains(hinge), "the lid is away: {is_away}");
    }
}

/// **A part brought while the former one sleeps follows its stamp** as any other: its author
/// took it out, put it back, and renamed it.
#[test]
fn a_part_brought_while_the_former_sleeps_follows_its_stamp() {
    for is_away in [false, true] {
        let (mut running, stamp, _, _out) = lid_apart(a_crate(), is_away);
        let bare = edited(&a_crate(), |world| {
            let lid = at(world, 2);
            assert!(world.set_parent(lid, None) && world.despawn(lid));
        });
        for record in [bare, a_crate(), renamed(&a_crate(), 2, "cover")] {
            running.edit(stamp, record);
            assert_eq!(running.follow().refused, []);
        }

        let world = &running.world;
        let is_lid = |one: &EntityId| {
            let member = world.get::<Member>(*one);
            member.is_some_and(|member| member.slot == id(2))
        };
        let lids = world.iter_entities().filter(is_lid);
        let mut names = lids.map(|lid| running.name(lid));
        assert!(names.all(|name| name == "cover"), "away: {is_away}");
    }
}

/// **A part asleep is left as it is, and said so**, as is a new one its author hangs from it.
#[test]
fn what_is_not_brought_to_a_part_asleep_is_said() {
    let (mut running, stamp, root, out) = lid_apart(a_crate(), true);
    let lid = out.as_ref().map(|out| out.entities().next());
    let (lid, known) = lid.flatten().expect("the lid is away");
    let edit = edited(&renamed(&a_crate(), 2, "cover"), |world| {
        let nail = world.spawn(Name::new("nail"));
        world.set_persistent_id(nail, id(4));
        assert!(world.set_parent(nail, Some(at(world, 2))));
    });

    running.edit(stamp, edit);
    let outcome = running.follow();

    let kinds = outcome.report.entries.iter().map(|entry| &entry.kind);
    assert!(kinds
        .into_iter()
        .all(|kind| matches!(kind, ReportKind::NotLoaded { .. })));
    let said: Vec<_> = outcome
        .report
        .entries
        .iter()
        .map(|one| one.entity)
        .collect();
    let nail = PersistentId::within(running.world.persistent_id(root).expect("alive"), id(4));
    assert_eq!(said.len(), 2);
    assert!(
        said.contains(&Some(known)) && said.contains(&Some(nail)),
        "{said:?}"
    );
    assert_eq!(running.world.entity_with_id(nail), None);
    let back = running.world.put_zone_in(out.expect("away"));
    assert!(back.is_ok());
    assert_eq!(running.name(lid), "lid");
}
