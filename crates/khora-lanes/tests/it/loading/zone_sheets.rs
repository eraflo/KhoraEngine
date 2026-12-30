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

//! The sheets of the zones left: each filed is written once, in filing order, after the
//! scenes are read.

use std::any::TypeId;
use std::sync::Arc;
use std::time::Duration;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::event::{BetweenSessions, Channel, Cursor, Mailbox, Reader};
use khora_core::lane::work::{Work, WorkRegistration};
use khora_data::ecs::{Name, World};
use khora_data::scene::{
    capture_world, write_scene_file, CompactEncoding, NoStamps, ZoneSheet, ZoneSheetRequest,
};
use khora_lanes::loading::{ZoneSheetInputs, ZoneSheetOutputs, ZoneSheetWork, LOADING};

use super::{paced, run, rush, Filed};

/// Less than any unit of work costs: a paced run takes one unit.
const ONE_UNIT: Duration = Duration::from_nanos(1);

/// Returns the sheet of a zone called `name` that `entities` were made in, not yet written.
fn left(name: &str, entities: usize) -> ZoneSheetRequest {
    let mut world = World::new();
    let level = capture_world(&world).expect("an empty world captures");
    let level = write_scene_file(&level, &CompactEncoding).expect("an empty level writes");
    let zone = ZoneId::named(name);
    world.set_active_zone(Some(zone));
    for _ in 0..entities {
        world.spawn(Name::new(name));
    }
    let gone = world.take_zone_out(zone);
    let id = AssetUUID::new_v5("levels/one.kscene");
    let directory = world.directory();
    let sheet = ZoneSheet::of(&gone, id, Arc::new(level), Arc::new(NoStamps), directory);
    ZoneSheetRequest {
        zone,
        entities,
        sheet: Arc::new(sheet),
    }
}

/// Returns the sheets of three zones left.
fn three() -> [ZoneSheetRequest; 3] {
    ["wood", "town", "cave"].map(|name| left(name, 2))
}

/// Returns the channel the sheets are filed on.
fn channel(filed: &Filed) -> Channel<ZoneSheetRequest> {
    let sheets = filed.runtime.resources.get::<Channel<ZoneSheetRequest>>();
    sheets.expect("installed with the saves").clone()
}

fn written(requests: &[ZoneSheetRequest]) -> Vec<bool> {
    let sheets = requests.iter().map(|request| &request.sheet);
    sheets.map(|sheet| sheet.is_written()).collect()
}

/// **The sheets are one kind of the family's work**, done after the scenes a game waits for.
#[test]
fn the_sheets_are_written_after_the_scenes_are_read() {
    let kinds: Vec<&str> = WorkRegistration::in_order(LOADING)
        .iter()
        .map(|kind| kind.name)
        .collect();
    let places = |name: &str| -> Vec<usize> {
        let kinds = kinds.iter().enumerate();
        kinds
            .filter(|(_, kind)| **kind == name)
            .map(|(place, _)| place)
            .collect()
    };

    let [sheets] = places(ZoneSheetWork::NAME)[..] else {
        panic!("one kind is called `{}`: {kinds:?}", ZoneSheetWork::NAME);
    };
    assert!(places("scenes").iter().all(|scenes| *scenes < sheets));
}

/// **Each sheet is one unit with a price**, more for a zone that held more; a run writes the
/// count it is given from the front, and leaves the rest.
#[test]
fn a_run_writes_only_the_count_of_sheets_it_is_given() {
    let requests = three();
    let mut inputs = ZoneSheetInputs {
        sheets: requests.to_vec(),
    };
    let units = ZoneSheetWork::units(&inputs);
    assert_eq!(units.len(), 3, "one unit per sheet: {units:?}");
    assert!(units.iter().all(|cost| *cost > Duration::ZERO), "{units:?}");

    ZoneSheetWork::run(2, &mut inputs, &mut ZoneSheetOutputs::default());

    assert_eq!(written(&requests), [true, true, false]);
    let waiting: Vec<ZoneId> = inputs.sheets.iter().map(|sheet| sheet.zone).collect();
    assert_eq!(waiting, [requests[2].zone]);
    ZoneSheetWork::run(9, &mut inputs, &mut ZoneSheetOutputs::default());
    assert_eq!(written(&requests), [true; 3]);
    assert!(ZoneSheetWork::units(&inputs).is_empty(), "nothing is left");
    let small = ZoneSheetInputs {
        sheets: vec![left("room", 1), left("country", 5000)],
    };
    let units = ZoneSheetWork::units(&small);
    assert!(units[0] < units[1], "{units:?}");
}

/// **Either lane, with no budget, writes every sheet filed.**
#[test]
fn either_lane_writes_every_sheet_filed() {
    for (lane, mut runs) in [
        ("rush", Box::new(rush()) as Box<dyn super::AnyLane>),
        ("paced", Box::new(paced())),
    ] {
        let filed = Filed::knowing(&[]);
        let requests = three();
        for request in &requests {
            channel(&filed).send(request.clone());
        }

        let _ = run(&mut *runs, &filed, None);

        assert_eq!(written(&requests), [true; 3], "{lane}");
        assert!(channel(&filed).is_empty(), "{lane}: a sheet still waits");
    }
}

/// **The sheets past the paced lane's budget wait in order**, for its next runs.
#[test]
fn the_sheets_past_the_budget_wait_in_order() {
    let filed = Filed::knowing(&[]);
    let requests = three();
    for request in &requests {
        channel(&filed).send(request.clone());
    }

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));

    assert_eq!(written(&requests), [true, false, false]);
    let unread = channel(&filed).read(&mut Cursor::default());
    let waiting: Vec<ZoneId> = unread.iter().map(|request| request.zone).collect();
    assert_eq!(waiting, [requests[1].zone, requests[2].zone]);
}

/// **The sheets are the `loading` family's mail**, held while it is off: one filed is never
/// forgotten.
#[test]
fn a_sheet_filed_while_the_family_is_off_is_held() {
    let channel = TypeId::of::<Channel<ZoneSheetRequest>>();
    let mailboxes: Vec<&Mailbox> = khora_script::inventory::iter::<Mailbox>
        .into_iter()
        .filter(|mailbox| (mailbox.channel)() == channel)
        .collect();

    let [mailbox] = mailboxes.as_slice() else {
        panic!("one family reads the sheets: {mailboxes:?}");
    };
    assert_eq!(
        (mailbox.family, mailbox.reader, mailbox.between_sessions),
        (LOADING, Reader::Take, BetweenSessions::Hold)
    );
}
