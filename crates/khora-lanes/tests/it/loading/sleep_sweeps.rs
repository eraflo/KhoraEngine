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

//! The searches for the ids no one names: run once nothing a game waits for is left to do.

use std::any::TypeId;
use std::sync::Arc;
use std::time::Duration;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::event::{BetweenSessions, Channel, Mailbox, Reader};
use khora_core::lane::work::{Work, WorkRegistration};
use khora_data::ecs::{Name, World};
use khora_data::scene::{
    capture_world, write_scene_file, CompactEncoding, NoStamps, SleepSweep, ZoneSheet,
};
use khora_lanes::loading::{SleepSweepInputs, SleepSweepOutputs, SleepSweepWork, LOADING};

use super::{paced, run, rush, Filed};

/// Returns a world of `alive` entities that left a zone of three, and the search of who names
/// those.
fn search(alive: usize) -> (World, SleepSweep) {
    let mut world = World::new();
    let level = capture_world(&world).expect("an empty world captures");
    let level = write_scene_file(&level, &CompactEncoding).expect("an empty level writes");
    let zone = ZoneId::named("wood");
    world.set_active_zone(Some(zone));
    for _ in 0..3 {
        world.spawn(Name::new("Tree"));
    }
    world.set_active_zone(None);
    for _ in 0..alive {
        world.spawn(Name::new("Rock"));
    }
    let gone = world.take_zone_out(zone);
    let id = AssetUUID::new_v5("levels/wood.kscene");
    let directory = world.directory();
    let sheet = ZoneSheet::of(&gone, id, Arc::new(level), Arc::new(NoStamps), directory);
    sheet.write().expect("it is written");
    let sweep = SleepSweep::of(&mut world, vec![Arc::new(sheet)]);
    (world, sweep)
}

/// **The searches come last of the family's work**: no one waits for them.
#[test]
fn the_searches_come_after_all_other_work() {
    let kinds = WorkRegistration::in_order(LOADING);
    let last = kinds.last().map(|kind| kind.name);
    assert_eq!(last, Some(SleepSweepWork::NAME));
}

/// **Each search is one unit with a price**, more in a world that holds more; a run does the
/// count it is given from the front, and leaves the rest.
#[test]
fn a_run_does_only_the_count_of_searches_it_is_given() {
    let (small, large) = (search(1), search(2_000));
    assert_eq!((small.1.entities(), large.1.entities()), (1, 2_000));
    let mut inputs = SleepSweepInputs {
        sweeps: vec![small.1.clone(), large.1.clone()],
    };
    let units = SleepSweepWork::units(&inputs);
    assert!(
        Duration::ZERO < units[0] && units[0] < units[1],
        "{units:?}"
    );

    SleepSweepWork::run(1, &mut inputs, &mut SleepSweepOutputs::default());

    assert_eq!([small.1.is_done(), large.1.is_done()], [true, false]);
    assert_eq!(small.1.entities(), 0, "nothing is left to read");
    SleepSweepWork::run(9, &mut inputs, &mut SleepSweepOutputs::default());
    assert!(large.1.is_done() && inputs.sweeps.is_empty());
}

/// **Either lane, with no budget, does the search filed**: its ids can be given back.
#[test]
fn either_lane_does_the_search_filed() {
    for (lane, mut runs) in [
        ("rush", Box::new(rush()) as Box<dyn super::AnyLane>),
        ("paced", Box::new(paced())),
    ] {
        let filed = Filed::knowing(&[]);
        let channel = filed.runtime.resources.get::<Channel<SleepSweep>>();
        let channel = channel.expect("installed with the saves").clone();
        let (mut world, sweep) = search(1);
        channel.send(sweep.clone());

        let _ = run(&mut *runs, &filed, None);

        assert!(sweep.is_done() && channel.is_empty(), "{lane}");
        assert_eq!(world.asleep_count(), 3, "{lane}");
        assert_eq!(sweep.give_back(&mut world), 3, "{lane}");
        assert_eq!(world.asleep_count(), 0, "{lane}");
    }
}

/// **The searches are the `loading` family's mail**, held while it is off.
#[test]
fn a_search_filed_while_the_family_is_off_is_held() {
    let channel = TypeId::of::<Channel<SleepSweep>>();
    let mailboxes: Vec<&Mailbox> = khora_script::inventory::iter::<Mailbox>
        .into_iter()
        .filter(|mailbox| (mailbox.channel)() == channel)
        .collect();

    let [mailbox] = mailboxes.as_slice() else {
        panic!("one family reads the searches: {mailboxes:?}");
    };
    assert_eq!(
        (mailbox.family, mailbox.reader, mailbox.between_sessions),
        (LOADING, Reader::Take, BetweenSessions::Hold)
    );
}
