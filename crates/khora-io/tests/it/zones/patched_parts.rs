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

//! An imprint that left its level broken up: each part of it follows the stamp where it went.

use khora_core::ecs::PersistentId;

use super::authors::{carry, live, name_of, reloaded};
use super::rig::{zone_of_level, Journey};
use super::saved::save;
use crate::stamped_project::{edited, rename, stamp_bytes, TURRET};

const FORT: &str = "levels/fort.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

/// **A part taken off an imprint follows the stamp**, the rest of the imprint still in its level
/// or taken elsewhere too.
#[test]
fn a_part_taken_off_an_imprint_follows_the_stamp() {
    for is_the_rest_gone in [false, true] {
        let mut journey = Journey::with_woods(&[TOWN, CAVE]);
        let in_the_level = journey.author_a_turret(FORT);
        for path in [FORT, TOWN, CAVE] {
            journey.arrive(path);
        }
        let root = PersistentId::within(zone_of_level(FORT).as_id(), in_the_level);
        let part = journey.project.turret.barrel;
        let barrel = PersistentId::within(root, part);
        let taken = live(&journey, barrel);
        carry(&mut journey, taken, Some(zone_of_level(CAVE)));
        if is_the_rest_gone {
            let turret = live(&journey, root);
            carry(&mut journey, turret, Some(zone_of_level(TOWN)));
        }
        let file = save(&mut journey, None);
        let newer = edited(&journey.project.turret.record, |world| {
            rename(world, part, "Long barrel");
        });
        journey.project.write(TURRET, &stamp_bytes(&newer));

        let (again, _) = reloaded(&journey, &file, None);

        let name = name_of(&again, barrel);
        assert_eq!(name, "Long barrel", "the rest gone: {is_the_rest_gone}");
    }
}
