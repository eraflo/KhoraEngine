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

//! The game saves: each filed is written by the runtime's `GameSaving`, in filing
//! order, after the scripts' compiles and before the assets.

use std::any::TypeId;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_core::asset::AssetUUID;
use khora_core::event::{BetweenSessions, Channel, Cursor, Mailbox, Reader, WhenFull};
use khora_core::lane::work::{Work, WorkRegistration};
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::World;
use khora_data::scene::saving::{GameLevel, GameSave, GameSaveRequest, GameSaving, SaveTicket};
use khora_data::scene::{NoLevels, NoStamps, SleepSweep, ZoneSheetRequest};
use khora_lanes::loading::{SaveInputs, SaveOutputs, SaveWork, LOADING};

use super::{asset, paced, run, rush, script, Filed};

/// Less than any unit of work costs: a paced run takes one unit.
const ONE_UNIT: Duration = Duration::from_nanos(1);

/// A `GameSaving` that writes nothing, and remembers the tickets it was asked, in order.
#[derive(Default)]
pub(crate) struct FakeSaving(Mutex<Vec<SaveTicket>>);

impl FakeSaving {
    fn asked(&self) -> Vec<SaveTicket> {
        self.0.lock_recovered().clone()
    }
}

impl GameSaving for FakeSaving {
    fn save(&self, request: GameSaveRequest) {
        self.0.lock_recovered().push(request.ticket);
    }
}

/// Installs in `runtime` the channels the game saves, the zones' sheets and the searches of
/// their ids are filed on, and who writes the saves: the family's lanes read them whatever kind of load a test files.
pub(crate) fn install_saves(runtime: &mut Runtime) -> (Channel<GameSaveRequest>, Arc<FakeSaving>) {
    let saves = Channel::<GameSaveRequest>::bounded(64, WhenFull::Reject);
    let saving = Arc::new(FakeSaving::default());
    runtime.resources.insert(saves.clone());
    let sheets = Channel::<ZoneSheetRequest>::bounded(64, WhenFull::Reject);
    runtime.resources.insert(sheets);
    let sweeps = Channel::<SleepSweep>::bounded(1, WhenFull::DropOldest);
    runtime.resources.insert(sweeps);
    runtime
        .resources
        .insert(Arc::clone(&saving) as Arc<dyn GameSaving>);
    (saves, saving)
}

/// Returns one save request per ticket, each of a file of its own.
fn requests(tickets: impl IntoIterator<Item = u64>) -> Vec<GameSaveRequest> {
    let photo = Arc::new(World::new().photo());
    let base = khora_data::scene::write_scene_file(
        &khora_data::scene::capture_world(&World::new()).expect("an empty world captures"),
        &khora_data::scene::CompactEncoding,
    );
    let base: Arc<SceneFile> = Arc::new(base.expect("an empty scene writes"));
    tickets
        .into_iter()
        .map(|ticket| GameSaveRequest {
            ticket: SaveTicket(ticket),
            save: GameSave {
                path: format!("slot-{ticket}.sav").into(),
                level: Some(GameLevel {
                    id: AssetUUID::new_v5("levels/one.kscene"),
                    file: Arc::clone(&base),
                }),
                goal: SerializationGoal::EditorInterchange,
            },
            photo: Arc::clone(&photo),
            zones: Default::default(),
            stamps: Arc::new(NoStamps),
            levels: Arc::new(NoLevels),
        })
        .collect()
}

/// Files one save per ticket, in order.
fn file(filed: &Filed, tickets: impl IntoIterator<Item = u64>) {
    for request in requests(tickets) {
        filed.saves.send(request);
    }
}

/// Returns the tickets of the saves still waiting, in order.
fn waiting(filed: &Filed) -> Vec<SaveTicket> {
    let unread = filed.saves.read(&mut Cursor::default());
    unread.iter().map(|request| request.ticket).collect()
}

/// The saves are a kind of the family's work, done after the compiles and before the assets' decodes.
#[test]
fn the_saves_are_done_after_the_compiles_and_before_the_decodes() {
    let kinds: Vec<&str> = WorkRegistration::in_order(LOADING)
        .iter()
        .map(|kind| kind.name)
        .collect();
    let place = |name: &str| {
        kinds
            .iter()
            .position(|kind| *kind == name)
            .unwrap_or_else(|| panic!("no kind is called `{name}`: {kinds:?}"))
    };

    assert_eq!(SaveWork::NAME, "saves");
    assert!(place("compiles") < place(SaveWork::NAME), "{kinds:?}");
    assert!(place(SaveWork::NAME) < place("decodes"), "{kinds:?}");
}

/// One script root, one save and one asset wait: a lane taking one unit a run compiles, saves, then decodes.
#[test]
fn a_save_waits_for_the_scripts_and_goes_before_the_assets() {
    let filed = Filed::knowing(&["a.obj"]);
    filed.file_assets(&["a.obj"]);
    file(&filed, [1]);
    filed.file_scripts(&[script("game", &["a.erg"])]);

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    assert_eq!(filed.compiler.asked().len(), 1, "the scripts first");
    assert!(filed.saving.asked().is_empty(), "the save went first");

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    assert_eq!(filed.saving.asked(), [SaveTicket(1)]);
    assert!(filed.decoding.asked().is_empty(), "the asset went first");

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    assert_eq!(filed.decoding.asked(), [asset("a.obj")]);
}

/// Either lane, with no budget, hands every save to who writes them, in filing order.
#[test]
fn either_lane_writes_every_save_filed_in_order() {
    for (lane, mut runs) in [
        ("rush", Box::new(rush()) as Box<dyn super::AnyLane>),
        ("paced", Box::new(paced())),
    ] {
        let filed = Filed::knowing(&[]);
        file(&filed, [1, 2, 3]);

        let _ = run(&mut *runs, &filed, None);

        assert_eq!(filed.saving.asked(), [1, 2, 3].map(SaveTicket), "{lane}");
        assert!(filed.saves.is_empty(), "{lane}: a save still waits");
    }
}

/// The paced lane leaves the saves past its budget in their channel, in order, and takes
/// them at its next runs.
#[test]
fn the_saves_past_the_budget_wait_in_order() {
    let filed = Filed::knowing(&[]);
    file(&filed, [1, 2, 3]);

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    assert_eq!(filed.saving.asked(), [SaveTicket(1)]);
    assert_eq!(waiting(&filed), [2, 3].map(SaveTicket));

    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    let _ = run(&mut paced(), &filed, Some(ONE_UNIT));
    assert_eq!(filed.saving.asked(), [1, 2, 3].map(SaveTicket));
    assert!(filed.saves.is_empty());
}

/// Each save is one unit with a price; a run writes the count it is given from the
/// front, and leaves the rest.
#[test]
fn a_run_writes_only_the_count_of_saves_it_is_given() {
    let fake = Arc::new(FakeSaving::default());
    let saving: Arc<dyn GameSaving> = Arc::clone(&fake) as Arc<dyn GameSaving>;
    let mut inputs = SaveInputs {
        saves: requests([1, 2, 3]),
        saving: &saving,
    };

    let units = SaveWork::units(&inputs);
    assert_eq!(units.len(), 3, "one unit per save: {units:?}");
    assert!(units.iter().all(|cost| *cost > Duration::ZERO), "{units:?}");
    SaveWork::run(2, &mut inputs, &mut SaveOutputs::default());
    assert_eq!(fake.asked(), [1, 2].map(SaveTicket));
    let left: Vec<_> = inputs.saves.iter().map(|save| save.ticket).collect();
    assert_eq!(left, [SaveTicket(3)]);

    SaveWork::run(9, &mut inputs, &mut SaveOutputs::default());
    assert_eq!(fake.asked(), [1, 2, 3].map(SaveTicket));
    assert!(SaveWork::units(&inputs).is_empty(), "nothing is left");
}

/// The saves are the `loading` family's mail, taken by it, and held while it is off: a save
/// filed is never forgotten.
#[test]
fn a_save_filed_while_the_family_is_off_is_held() {
    let channel = TypeId::of::<Channel<GameSaveRequest>>();
    let mailboxes: Vec<&Mailbox> = khora_script::inventory::iter::<Mailbox>
        .into_iter()
        .filter(|mailbox| (mailbox.channel)() == channel)
        .collect();

    let [mailbox] = mailboxes.as_slice() else {
        panic!("one family reads the game saves: {mailboxes:?}");
    };
    assert_eq!(
        (mailbox.family, mailbox.reader, mailbox.between_sessions),
        (LOADING, Reader::Take, BetweenSessions::Hold)
    );
}
