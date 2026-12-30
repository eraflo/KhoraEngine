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

//! A place landing while its sheet, just written, is still let go of by whoever wrote it.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;
use khora_data::scene::{SceneRecord, StampSource};

use super::rig::{zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";

/// How long the slow source waits before it gives up.
const LONG: Duration = Duration::from_secs(3);

/// No stamp; dropped, it says so, then waits to be told that the place landed.
struct SlowToGo {
    is_going: Sender<()>,
    landed: Mutex<Receiver<()>>,
    /// Told whether the place landed meanwhile.
    outcome: Sender<bool>,
}

impl StampSource for SlowToGo {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        Err(format!("no stamp {id}"))
    }
}

impl Drop for SlowToGo {
    fn drop(&mut self) {
        let _ = self.is_going.send(());
        let landed = self.landed.lock_recovered().recv_timeout(LONG);
        let _ = self.outcome.send(landed.is_ok());
    }
}

/// **A place lands without waiting for the one who wrote its sheet**: what is let go of off the
/// frame never holds a frame.
#[test]
fn a_landing_waits_for_no_writer() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    journey.sheets_wait = true;
    let (is_going, going) = channel();
    let (land, landed) = channel();
    let (outcome, told) = channel();
    let stamps = Arc::new(SlowToGo {
        is_going,
        landed: Mutex::new(landed),
        outcome,
    });
    let hub = journey.engine.hub();
    assert!(hub.close_zone(journey.world(), zone_of_level(WOOD), stamps));
    let mut sheets = Vec::new();
    while sheets.is_empty() {
        journey.frame();
        sheets = journey.sheets_filed();
    }
    journey.open(WOOD);

    std::thread::scope(|scope| {
        scope.spawn(move || {
            for request in sheets {
                request.sheet.write().expect("written");
            }
        });
        going.recv().expect("the source is let go of");
        journey.settle();
        let _ = land.send(());
    });

    assert_eq!(told.recv(), Ok(true), "the frames waited for the writer");
}
