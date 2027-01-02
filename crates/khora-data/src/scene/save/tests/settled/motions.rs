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

//! What waking a body leaves of its motion as the save holds it: all but its sleep.

use super::*;
use crate::scene::record::{Record, RecordName, ReportEntry};
use crate::scene::{write_save_file, MsgPackEncoding, SceneEncoding, TextEncoding};

/// Every encoding a sheet may be written in.
const ENCODINGS: [&dyn SceneEncoding; 3] = [&CompactEncoding, &TextEncoding, &MsgPackEncoding];

/// Returns `save`, each motion of the house made by `forge` of the one it has, that sheet written
/// with `encoding`.
#[track_caller]
fn forged(
    save: &SceneFile,
    forge: impl Fn(&mut Record),
    encoding: &dyn SceneEncoding,
) -> SceneFile {
    let mut save = SaveFile::read(save).expect("it reads");
    let mut own = sheet(&save, SheetKey::Game);
    let mut met = 0;
    let added = own.sheet.added.pages.iter_mut();
    for page in added.chain(&mut own.sheet.drawn.pages) {
        let at = page.components.iter().position(|one| one == "BodyMotion");
        let motions = at.and_then(|at| page.columns.get_mut(at));
        for value in motions.into_iter().flatten() {
            let mut motion = Record::clone(value);
            forge(&mut motion);
            *value = motion.into();
            met += 1;
        }
    }
    assert!(met > 0, "no motion in the house");
    let own = write_save_file(&own, encoding).expect("it is written");
    save.set_sheet(SheetKey::Game, own);
    save.to_file()
}

/// Loads `save` over `files`; returns the game and what the load told, or why it is refused.
fn told(save: &SceneFile, files: &Files) -> Result<(World, Vec<ReportEntry>), String> {
    let mut world = World::new();
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let house = files.house().expect("it has one");
    let game = GameToOpen {
        save,
        level: Some((asset(HOUSE), &house)),
        levels: files,
        without: &[],
    };
    let read = prepare_save_with(&catalog, hold, game, files);
    let (prepared, mut said, _) = read.map_err(|why| format!("{why:?}"))?;
    said.extend(prepared.commit(&mut world, Identity::Keep).report.entries);
    Ok((world, said))
}

/// Returns a save of a game over `files`, a crate of its own in the house if `is_made`.
fn a_save(files: &Files, is_made: bool) -> SceneFile {
    let mut game = Game::start(files);
    if is_made {
        let made = put(&mut game.world, 100, "Made", 5.0);
        game.world.add_component(made, body()).expect("it had none");
        game.settle();
    }
    game.save()
}

/// Returns the fields of `motion`, a struct.
#[track_caller]
fn fields(motion: &mut Record) -> &mut Vec<(RecordName, Record)> {
    match motion {
        Record::Struct { fields, .. } => fields,
        other => panic!("a motion is a struct, not {other:?}"),
    }
}

/// How a save's motion is damaged.
type Damage = fn(&mut Record);

const DAMAGED: [(&str, Damage); 4] = [
    ("a speed not told", |motion| {
        fields(motion).retain(|(name, _)| name != "linear");
    }),
    ("a field nobody knows", |motion| {
        fields(motion).push(("spin".into(), Record::Bool(true)));
    }),
    ("a speed that is text", |motion| {
        for (name, value) in fields(motion) {
            if name == "linear" {
                *value = Record::Str("fast".to_owned());
            }
        }
    }),
    ("no struct at all", |motion| *motion = Record::Bool(true)),
];

/// **Waking a body hides nothing of what is wrong with its motion**: over a level that changed,
/// the load tells the same as over the same one, or is refused as there; what it adapts wakes.
#[test]
fn what_is_wrong_with_a_motion_is_told_whether_the_body_wakes_or_not() {
    let files = Files::new();
    let patched = files.renaming(HOUSE, 1);
    let mut wrong = Vec::new();
    let cases = DAMAGED.iter().flat_map(|one| [(one, false), (one, true)]);
    for ((what, damage), is_made) in cases {
        let save = a_save(&files, is_made);
        for encoding in ENCODINGS {
            let save = forged(&save, damage, encoding);
            let same = told(&save, &files).map(|(_, said)| said);

            let read = told(&save, &patched);
            if let Ok((world, _)) = &read {
                let mut motions = world.query::<&BodyMotion>();
                assert!(motions.all(|motion| !motion.asleep), "asleep, {what}");
            }
            let woken = read.map(|(_, said)| said);

            if woken != same {
                let what = format!("{what}, a crate made: {is_made}");
                wrong.push(format!(
                    "{what}, {}:\n  asleep {same:?}\n  awake {woken:?}",
                    encoding.id()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// **A sheet in any encoding wakes its bodies as fast as they were**, or leaves them asleep.
#[test]
fn a_motion_is_kept_in_every_encoding() {
    let files = Files::new();
    let mut game = Game::start(&files);
    let motion = BodyMotion {
        linear: Vec3::new(0.1, -1.0e-7, 3.0e8),
        angular: Vec3::new(1.0 / 3.0, 0.0, -0.0),
        asleep: true,
    };
    let one = game.bodies(0)[0];
    assert!(game.world.set_component(one, motion));
    let save = game.save();
    for encoding in ENCODINGS {
        let save = forged(&save, |_| (), encoding);
        for (files, asleep) in [(files.clone(), true), (files.renaming(HOUSE, 1), false)] {
            let game = Game::load(&save, &files, &[]);

            let held = game.world.get::<BodyMotion>(game.bodies(0)[0]).copied();
            let expected = BodyMotion { asleep, ..motion };
            assert_eq!(held, Some(expected), "{}", encoding.id());
        }
    }
}
