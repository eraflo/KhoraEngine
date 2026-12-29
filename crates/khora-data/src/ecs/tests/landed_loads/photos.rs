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

//! What a photo of a world, or the world gone back to one, knows of a load that landed since.

use super::*;
use crate::ecs::tests::sheets::{last_laid, wipe};

/// Its rows on the page the photo shares, or on pages of a zone's own.
#[test]
fn a_photo_taken_before_a_landing_does_not_see_it() {
    let level = family_of(12);
    for into in [None, Some(zone(1))] {
        let context = format!("into {into:?}");
        let mut world = World::new();
        world.set_zone_layout(8);
        stock(&mut world, 0, 6);
        let load = prepared(&world, &level, into);
        let then = holdings(&world);
        let photo = world.photo();
        let sheet = world.lay_sheet();

        let landed = land(&mut world, load);

        let with = holdings(&world);
        assert_eq!(with.len(), 18, "{context}");
        assert_all_kept(&then, &with, &context);
        assert_eq!(holdings(&photo), then, "{context}: the photo");
        assert_eq!(holdings(last_laid(&world).1), then, "{context}: the sheet");

        wipe(&mut world, sheet);
        assert_eq!(holdings(&world), then, "{context}: gone back");
        assert_eq!(world.zones().count(), 0, "{context}");
        for entity in &landed {
            assert!(!world.contains(*entity), "{context}: {entity:?} lives");
        }
        let made = stock(&mut world, 50, 40);
        let ids = numbers(&made);
        assert_eq!(ids.len(), 40, "{context}: an id is given twice");
        assert!(ids.is_disjoint(&numbers(&landed)), "{context}");
        for entity in made {
            assert!(world.despawn(entity));
        }

        // The same level lands again, under the identities it had.
        let load = prepared(&world, &level, into);
        let again = land(&mut world, load);
        assert!(numbers(&again).is_disjoint(&numbers(&landed)), "{context}");
        let twice = holdings(&world);
        for (first, second) in landed.iter().zip(&again) {
            let (first, second) = (&with[&number(*first)], &twice[&number(*second)]);
            assert_eq!(first.id, second.id, "{context}");
            assert_eq!(first.cargo, second.cargo, "{context}");
        }
        assert_eq!(holdings(&photo), then, "{context}: the photo at last");
        assert_eq!(world.press_sheet(), Some(sheet));
        assert_every_index_serves(&mut world, &context);
    }
}
