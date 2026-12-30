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

//! What a game keeps outside its world: what it may hold, and its values taken, read and put.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::Runtime;
use serde::{Deserialize, Serialize, Serializer};

use super::*;
use crate::ecs::AssetRef;
use crate::scene::{SaveError, SaveFile};

/// What was done of the story.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct QuestLog {
    done: Vec<String>,
    #[serde(default)]
    stage: u32,
    hero: Option<PersistentId>,
}
crate::register_save_section!(QuestLog, "tests/quest_log");

/// The quest log of an older build: no stage, its fields in another order.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct OlderQuestLog {
    hero: Option<PersistentId>,
    done: Vec<String>,
}

/// How long the game was played.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct PlayClock {
    seconds: f64,
}
crate::register_save_section!(PlayClock, "tests/play_clock");

/// Refuses to be written at 1, panics at 2.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stubborn {
    #[serde(serialize_with = "written_when_willing")]
    mood: u8,
}
crate::register_save_section!(Stubborn, "tests/stubborn");

fn written_when_willing<S: Serializer>(mood: &u8, serializer: S) -> Result<S::Ok, S::Error> {
    match mood {
        1 => Err(serde::ser::Error::custom("the ink is dry")),
        2 => panic!("the ink is spilled"),
        mood => serializer.serialize_u8(*mood),
    }
}

/// Everything plain a section may hold, identities among it.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Notebook {
    seen: HashMap<String, Vec<(PersistentId, u32)>>,
    drawn: Option<AssetUUID>,
    mood: Mood,
    at: [f32; 3],
}

/// How the player feels.
#[derive(Clone, Default, Serialize, Deserialize)]
enum Mood {
    #[default]
    Calm,
    Afraid(PersistentId),
    Torn {
        between: Vec<String>,
    },
}

/// Points at an entity.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Follower {
    whom: Option<EntityId>,
}

/// Points at entities far inside.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Party {
    camps: BTreeMap<String, Vec<Camp>>,
}

/// Where a part of the party sleeps.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Camp {
    guard: Guard,
}

/// Who watches a camp.
#[derive(Clone, Default, Serialize, Deserialize)]
enum Guard {
    #[default]
    None,
    One(EntityId),
}

/// Holds a mesh.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Trophy {
    shape: Option<AssetRef<Mesh>>,
}

/// Holds meshes far inside.
#[derive(Clone, Default, Serialize, Deserialize)]
struct TrophyRoom {
    shelves: Vec<(u32, Trophy)>,
}

/// Read by its shape: no trace says what it is.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Loose {
    Count(u32),
    Name(String),
}

/// Holds what cannot be traced.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Ledger {
    entries: Vec<Loose>,
}

/// Bears the name of the quest log.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Impostor {
    count: u32,
}

/// Names, without registering it, the section `$section`: a registered one is every test's.
macro_rules! section_of_a_test {
    ($($section:ident = $name:expr),+ $(,)?) => {
        $(impl SaveSection for $section {
            const NAME: &'static str = $name;
        })+
    };
}

section_of_a_test!(
    Notebook = "tests/notebook",
    Follower = "tests/follower",
    Party = "tests/party",
    Trophy = "tests/trophy",
    TrophyRoom = "tests/trophy_room",
    Ledger = "tests/ledger",
    Impostor = QuestLog::NAME,
);

/// Fails unless the section `registration` is refused, by its name.
#[track_caller]
fn assert_refused(registration: SaveSectionRegistration) {
    let plain = SaveSectionRegistration::of::<PlayClock>();
    let name = registration.name;
    let refused = check_save_sections([&plain, &registration]);
    let why = refused.expect_err(name);
    assert!(why.contains(name), "`{name}` is not named: {why}");
    assert!(!why.contains(PlayClock::NAME), "{why}");
}

/// **A section holds plain values**: one that can name an entity or an asset, at any depth, one
/// whose form is not known in full, and a name taken twice are refused, named. An identity is a
/// plain value.
#[test]
fn a_section_naming_an_entity_is_refused() {
    let plain = [
        SaveSectionRegistration::of::<QuestLog>(),
        SaveSectionRegistration::of::<PlayClock>(),
        SaveSectionRegistration::of::<Notebook>(),
    ];
    assert_eq!(check_save_sections(&plain), Ok(()));
    assert_eq!(check_save_sections([]), Ok(()));
    let linked = check_save_sections(SaveSectionRegistration::all());
    assert_eq!(linked, Ok(()), "those registered here");

    assert_refused(SaveSectionRegistration::of::<Follower>());
    assert_refused(SaveSectionRegistration::of::<Party>());
    assert_refused(SaveSectionRegistration::of::<Trophy>());
    assert_refused(SaveSectionRegistration::of::<TrophyRoom>());
    assert_refused(SaveSectionRegistration::of::<Ledger>());

    let twice = [
        SaveSectionRegistration::of::<QuestLog>(),
        SaveSectionRegistration::of::<PlayClock>(),
        SaveSectionRegistration::of::<Impostor>(),
    ];
    let why = check_save_sections(&twice).expect_err("one name, two sections");
    assert!(why.contains(QuestLog::NAME), "{why}");
}

/// **Each section's form is traced once, and is its own.**
#[test]
fn a_section_is_traced_once() {
    let quests = SaveSectionRegistration::of::<QuestLog>().traced;
    let clock = SaveSectionRegistration::of::<PlayClock>().traced;

    assert!(quests().summary.complete);
    assert!(std::ptr::eq(quests(), quests()));
    assert_ne!(
        quests().summary.fingerprint,
        clock().summary.fingerprint,
        "two sections, two forms"
    );
}

/// Returns a runtime, and the sections it plays with.
fn host() -> (Runtime, SaveSections) {
    let (mut runtime, sections) = (Runtime::new(), SaveSections::default());
    sections.adopt(&mut runtime);
    (runtime, sections)
}

/// Returns the section `T` as `runtime` holds it.
#[track_caller]
fn slot<T: SaveSection>(runtime: &Runtime) -> Arc<RwLock<T>> {
    let held = runtime.resources.get::<Arc<RwLock<T>>>().cloned();
    held.unwrap_or_else(|| panic!("`{}` is not in the runtime", T::NAME))
}

/// Returns the value of the section `T` of `runtime`.
#[track_caller]
fn value<T: SaveSection>(runtime: &Runtime) -> T {
    slot::<T>(runtime).read().expect("nobody panicked").clone()
}

/// Has the section `T` of `runtime` be `value`.
#[track_caller]
fn set<T: SaveSection>(runtime: &Runtime, value: T) {
    *slot::<T>(runtime).write().expect("nobody panicked") = value;
}

/// Returns a log of `stage`, a few things done.
fn log_at(stage: u32) -> QuestLog {
    QuestLog {
        done: vec!["the well".to_owned(), format!("stage {stage}")],
        stage,
        hero: Some(PersistentId::named("hero")),
    }
}

/// Returns what a save holding `sections` alone gives to be read.
fn of_a_file(sections: &[(&str, Vec<u8>)]) -> HeldSections {
    let sections = sections.iter();
    let sections = sections.map(|(name, bytes)| ((*name).to_owned(), bytes.clone()));
    of_file_holding(sections.collect())
}

/// Returns what a save whose sections are `written` gives to be read.
fn of_file_holding(written: BTreeMap<String, Vec<u8>>) -> HeldSections {
    let mut save = SaveFile::default();
    save.sections = written;
    HeldSections::of_file(&save)
}

/// **Every registered section is in the runtime once adopted**, at its default, and one put
/// there before or since is the one saved.
#[test]
fn the_section_in_the_runtime_is_the_one_adopted() {
    let mut runtime = Runtime::new();
    let own = Arc::new(RwLock::new(log_at(3)));
    runtime.resources.insert(Arc::clone(&own));
    let sections = SaveSections::default();

    sections.adopt(&mut runtime);

    assert!(Arc::ptr_eq(&slot::<QuestLog>(&runtime), &own));
    assert_eq!(value::<PlayClock>(&runtime), PlayClock::default());
    let since = Arc::new(RwLock::new(PlayClock { seconds: 5.0 }));
    runtime.resources.insert(Arc::clone(&since));
    sections.adopt(&mut runtime);
    assert!(Arc::ptr_eq(&slot::<PlayClock>(&runtime), &since));
    assert!(Arc::ptr_eq(&slot::<QuestLog>(&runtime), &own));

    let then = sections.now();
    own.write().expect("sound").stage = 9;
    since.write().expect("sound").seconds = 9.0;
    sections.put(&then);
    assert_eq!(*own.read().expect("sound"), log_at(3));
    assert_eq!(since.read().expect("sound").seconds, 5.0);
}

/// **What is held is the moment it was taken**: written and read by another run, whatever
/// changed since.
#[test]
fn sections_held_are_those_of_the_moment() {
    let (runtime, sections) = host();
    set(&runtime, log_at(1));
    set(&runtime, PlayClock { seconds: 60.0 });
    let held = sections.now();
    set(&runtime, log_at(2));

    let bytes = held.to_bytes().expect("plain values are written");

    let (other, there) = host();
    let read = there.read(of_file_holding(bytes)).expect("they read");
    assert_eq!(value::<QuestLog>(&other), QuestLog::default(), "not put");
    there.put(&read);
    assert_eq!(value::<QuestLog>(&other), log_at(1));
    assert_eq!(value::<PlayClock>(&other).seconds, 60.0);
    assert_eq!(value::<QuestLog>(&runtime), log_at(2), "another game's");
}

/// **A section is written by the names of its fields**: one added since a save takes its
/// default, and their order is of no matter.
#[test]
fn a_field_added_to_a_section_takes_its_default() {
    let (runtime, sections) = host();
    set(&runtime, log_at(9));
    let older = OlderQuestLog {
        hero: Some(PersistentId::named("hero")),
        done: vec!["the well".to_owned()],
    };
    let bytes = rmp_serde::to_vec_named(&older).expect("written");

    let read = sections.read(of_a_file(&[(QuestLog::NAME, bytes)]));
    sections.put(&read.expect("the older one reads"));

    let expected = QuestLog {
        done: older.done.clone(),
        stage: 0,
        hero: older.hero,
    };
    assert_eq!(value::<QuestLog>(&runtime), expected);
    let written = sections.now().to_bytes().expect("written");
    let back: OlderQuestLog =
        rmp_serde::from_slice(&written[QuestLog::NAME]).expect("by the names of its fields");
    assert_eq!(back, older);
}

/// **A section the save lacks takes its default**, and one no build registers is kept as it was
/// written, until the sections start over.
#[test]
fn a_section_nobody_registers_is_kept_until_a_reset() {
    let (runtime, sections) = host();
    set(&runtime, log_at(4));
    let gone = ("tests/of_a_mod", vec![0xC1, 0, 1, 2]);

    let read = sections.read(of_a_file(std::slice::from_ref(&gone)));
    sections.put(&read.expect("it is not read"));

    assert_eq!(value::<QuestLog>(&runtime), QuestLog::default());
    let kept = |sections: &SaveSections| {
        let mut written = sections.now().to_bytes().expect("written");
        written.remove(gone.0)
    };
    assert_eq!(kept(&sections), Some(gone.1.clone()));
    set(&runtime, log_at(4));
    sections.reset();
    assert_eq!(value::<QuestLog>(&runtime), QuestLog::default());
    assert_eq!(kept(&sections), None);
}

/// **A section that does not read is named, and nothing changes.**
#[test]
fn a_section_of_another_shape_is_named() {
    let (runtime, sections) = host();
    set(&runtime, log_at(4));
    let clock = rmp_serde::to_vec_named(&PlayClock { seconds: 7.0 }).expect("written");

    for bytes in [vec![], vec![0xC3], vec![0xC1; 9], clock.clone()] {
        let context = format!("{bytes:?}");
        let held = of_a_file(&[(PlayClock::NAME, clock.clone()), (QuestLog::NAME, bytes)]);
        let unread = sections.read(held).expect_err(&context);
        assert_eq!(unread.name, QuestLog::NAME, "{context}");
        assert!(!unread.why.is_empty(), "{context}");
    }

    assert_eq!(value::<QuestLog>(&runtime), log_at(4));
    assert_eq!(value::<PlayClock>(&runtime), PlayClock::default());
}

/// **A section that cannot be written is named**, whether it says so or panics.
#[test]
fn a_section_that_cannot_be_written_is_named() {
    let (runtime, sections) = host();
    for (mood, said) in [(1, "the ink is dry"), (2, "the ink is spilled")] {
        set(&runtime, Stubborn { mood });

        match sections.now().to_bytes() {
            Err(SaveError::Section { name, why }) => {
                assert_eq!(name, Stubborn::NAME);
                assert!(why.contains(said), "{why}");
            }
            other => panic!("mood {mood}: {other:?}"),
        }
    }
    set(&runtime, Stubborn { mood: 3 });
    assert!(sections.now().to_bytes().is_ok());
}

/// A purse whose owner has not looked, found it empty, or counted it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Purse {
    counted: Option<Option<u32>>,
}

/// Panics as it is read at 77.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Brittle {
    #[serde(deserialize_with = "read_when_whole")]
    cracks: u8,
}

fn read_when_whole<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u8, D::Error> {
    let cracks = u8::deserialize(from)?;
    assert!(cracks != 77, "it falls apart");
    Ok(cracks)
}

section_of_a_test!(Purse = "tests/purse", Brittle = "tests/brittle");

/// Returns `value` as another run reads what this one wrote of it.
#[track_caller]
fn found_again<T: SaveSection>(value: T) -> T {
    let mut runtime = Runtime::new();
    let place = slot::slot_of::<T>(&mut runtime);
    set(&runtime, value);
    let bytes = place.now().to_bytes().expect("it is written");
    set(&runtime, T::default());
    place.read(&bytes).expect("it reads").put();
    self::value(&runtime)
}

/// **A section the boot accepts is found again as it was**: an optional value that is there and
/// holds nothing is not one that is missing.
#[test]
fn an_optional_value_holding_nothing_is_found_again() {
    let purse = SaveSectionRegistration::of::<Purse>();
    if check_save_sections([&purse]).is_err() {
        // Refused at boot, named: no value of it is ever lost.
        return;
    }
    for counted in [None, Some(Some(3)), Some(None)] {
        let purse = Purse { counted };
        assert_eq!(found_again(purse.clone()), purse);
    }
}

/// **A section whose reading panics is one that does not read**, and what it held stands.
#[test]
fn a_section_whose_reading_panics_does_not_read() {
    assert_eq!(found_again(Brittle { cracks: 3 }), Brittle { cracks: 3 });
    let mut runtime = Runtime::new();
    let place = slot::slot_of::<Brittle>(&mut runtime);
    set(&runtime, Brittle { cracks: 77 });
    let bytes = place.now().to_bytes().expect("it is written");
    set(&runtime, Brittle { cracks: 1 });

    let why = place.read(&bytes).map(drop).expect_err("it panics");

    assert!(why.contains("it falls apart"), "{why}");
    assert_eq!(value::<Brittle>(&runtime), Brittle { cracks: 1 });
}

/// **What is held goes back where the section is**: in the one put in the runtime since it was
/// taken, once adopted.
#[test]
fn sections_held_go_back_in_the_one_adopted_since() {
    let (mut runtime, sections) = host();
    set(&runtime, log_at(1));
    let held = sections.now();
    let since = Arc::new(RwLock::new(log_at(5)));
    runtime.resources.insert(Arc::clone(&since));
    sections.adopt(&mut runtime);

    sections.put(&held);

    assert_eq!(value::<QuestLog>(&runtime), log_at(1));
}
