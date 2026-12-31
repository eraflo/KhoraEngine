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

//! Whether an opening prepared still fits the travellers met.

use std::collections::BTreeSet;

use super::*;
use crate::scene::{prepare_zone_with, NoLevels};

/// **An opening fits while the travellers met are those it was prepared for**: one it brings
/// met since, or one it left out forgotten since, and it is to be prepared again.
#[test]
fn an_opening_fits_the_travellers_it_was_prepared_for() {
    let level = level(|world| {
        for (n, name) in [(1, "player"), (2, "horse")] {
            let one = put(world, n, name, 1.0);
            make_traveller(world, one, name);
        }
    });
    let [player, horse, other] =
        ["player", "horse", "other"].map(|name| PersistentId::named(&format!("traveller:{name}")));
    let mut world = World::new();
    let had = BTreeSet::from([player]);
    let zone = zone(1);
    let directory = world.directory();
    let opening = ZoneOpening {
        zone,
        level: AssetUUID::new_v5(LEVEL),
        file: &file(&level),
        sheet: None,
        had: &had,
        directory: &directory,
        away: &[],
        levels: &NoLevels,
        without: &[],
    };
    let hold = world.hold_reservations();
    let prepared = prepare_zone_with(&world.load_catalog(), hold, opening, &Files::default());
    let (prepared, _) = prepared.expect("the level reads");

    assert!(prepared.opens(zone, &had));
    assert!(prepared.opens(zone, &BTreeSet::from([player, other])));
    assert!(!prepared.opens(zone, &BTreeSet::from([player, horse])));
    assert!(!prepared.opens(zone, &BTreeSet::new()));
    assert!(!prepared.opens(ZoneId::named("town"), &had));
    prepared.abandon(&mut world);
}
