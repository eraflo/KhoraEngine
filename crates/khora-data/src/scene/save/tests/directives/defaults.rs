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

//! A field newer than a save starts at the value the studio gives, in each whole component the
//! save holds that lacks it, and nowhere else.

use std::sync::Arc;

use khora_core::problems::ProblemSeverity;
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::*;
use crate::ecs::FieldProblem;
use crate::scene::record::{Record, RecordName, VariantPayload};
use crate::scene::{read_scene_file, write_save_file, write_scene_file, Away, SaveRecord};

/// How much a creature bears.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
struct SaveBounds {
    #[serde(default)]
    most: f32,
    least: f32,
}

/// What a creature lives by; its armour was a shield.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SaveHealth {
    points: f32,
    #[component(formerly = "shield")]
    armour: i32,
    bounds: SaveBounds,
}

/// Two ends in order, and a mark.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, check = SaveSpan::check)]
struct SaveSpan {
    least: f32,
    greatest: f32,
    mark: i32,
}

impl SaveSpan {
    fn check(&self) -> Vec<FieldProblem> {
        let found = (self.greatest < self.least).then(|| FieldProblem {
            field: "greatest",
            severity: ProblemSeverity::Error,
            message: "the ends are out of order".to_owned(),
        });
        found.into_iter().collect()
    }
}

/// A health with every field told apart.
const HEALTH: SaveHealth = SaveHealth {
    points: 9.0,
    armour: 7,
    bounds: SaveBounds {
        most: 6.0,
        least: 2.0,
    },
};

/// Returns the directive by which the field `path` of `component` starts at `value`.
fn starting(component: &str, path: &str, value: &str) -> String {
    format!(
        "Default(name: \"start\", component: \"{component}\", path: \"{path}\", value: {value})"
    )
}

/// What is done to the fields of a value, to have it as an older build wrote it.
type Age = fn(&mut Vec<(RecordName, Record)>);

/// Applies `age` to each `component` of `record`, held whole; returns how many there were.
fn age_in(record: &mut SceneRecord, component: &str, age: Age) -> usize {
    let mut count = 0;
    for page in &mut record.pages {
        let columns = page.components.iter().zip(&mut page.columns);
        for (_, column) in columns.filter(|(name, _)| *name == component) {
            for cell in column {
                let Record::Struct { fields, .. } = &mut **cell else {
                    panic!("no struct: {cell:?}");
                };
                age(fields);
                count += 1;
            }
        }
    }
    count
}

/// Returns `save` with each whole `component` it holds as `age` makes it; there are `expected`.
#[track_caller]
fn aged(save: &SceneFile, component: &str, age: Age, expected: usize) -> SceneFile {
    let mut save = SaveFile::read(save).expect("it reads");
    let mut count = 0;
    let zones = save.zones.iter().map(|saved| SheetKey::Zone(saved.zone));
    let keys: Vec<SheetKey> = zones.chain([SheetKey::Game]).collect();
    for key in keys {
        let SaveRecord { mut sheet, .. } = sheet(&save, key);
        for part in [&mut sheet.drawn, &mut sheet.added, &mut sheet.witnesses] {
            count += age_in(part, component, age);
        }
        let whole = SaveRecord {
            sheet,
            ..super::sheet(&save, key)
        };
        let whole = write_save_file(&whole, &CompactEncoding).expect("it is written");
        save.set_sheet(key, whole);
    }
    for away in &mut save.away {
        let mut record = read_scene_file(&away.record).expect("it reads");
        count += age_in(&mut record, component, age);
        *away = Arc::new(Away {
            record: write_scene_file(&record, &CompactEncoding).expect("it is written"),
            ..Away::clone(away)
        });
    }
    assert_eq!(count, expected, "whole components in the save");
    save.to_file()
}

/// Has a health lack its armour.
fn no_armour(fields: &mut Vec<(RecordName, Record)>) {
    let count = fields.len();
    fields.retain(|(name, _)| name != "armour");
    assert_eq!(fields.len() + 1, count, "it had one");
}

/// Returns files whose crate of zone 1 has a health, its armour being `armour`.
fn files_with_health(armour: i32) -> Files {
    Files::new().editing(level_of(1), |world| {
        let one = at(world, CRATE);
        let health = SaveHealth { armour, ..HEALTH };
        world.add_component(one, health).expect("it had none");
    })
}

/// Returns the health of the entity known as `known`.
#[track_caller]
fn health(game: &Game, known: PersistentId) -> SaveHealth {
    let health = game.world.get::<SaveHealth>(the(game, known));
    *health.expect("it has one")
}

/// Returns a game over `files` with a health on an entity the game made in its house, on one made
/// in zone 3, left, and on the crate of zone 2; with who those are.
#[track_caller]
fn with_health_given(files: &Files) -> (Game, [PersistentId; 3]) {
    let mut game = Game::start(files);
    game.open(3);
    let made = [None, Some(zone(3))].map(|place| {
        game.world.set_active_zone(place);
        let one = game.world.spawn((placed(0.0), Name::new("Made"), HEALTH));
        game.world.persistent_id(one).expect("it lives")
    });
    game.world.set_active_zone(None);
    let known = within(2, id(CRATE));
    let one = the(&game, known);
    game.world.add_component(one, HEALTH).expect("it had none");
    game.leave(3);
    let [in_the_house, in_the_barn] = made;
    (game, [in_the_house, known, in_the_barn])
}

/// **A field the save lacks starts at the studio's value** on what the game made, in a zone left
/// too, and on what it gave an entity of a level; the values beside it are the player's.
#[test]
fn a_field_the_save_lacks_starts_at_the_studios_value() {
    let files = Files::new();
    let (mut game, everyone) = with_health_given(&files);
    let save = aged(&game.save(), "SaveHealth", no_armour, 3);
    let armours = |files: &Files| {
        let mut game = Game::load(&save, files, &[]);
        game.open(3);
        let held = everyone.map(|known| health(&game, known));
        (held, game)
    };
    let zeroed = SaveHealth {
        armour: 0,
        ..HEALTH
    };
    let defaulted = |entry: &ReportEntry| entry.kind == ReportKind::Defaulted;
    let (held, game) = armours(&files);
    assert_eq!(held, [zeroed; 3], "no directive");
    assert!(game.said.iter().any(defaulted), "{:?}", game.said);

    let (held, game) = armours(&saying(&files, &[starting("SaveHealth", "armour", "50")]));

    let armoured = SaveHealth {
        armour: 50,
        ..HEALTH
    };
    assert_eq!(held, [armoured; 3]);
    let told: BTreeSet<_> = directed(&game, "start").into_iter().collect();
    let expected = everyone.map(|known| (Some(known), "SaveHealth", "armour"));
    assert_eq!(told, expected.into());
    assert!(!game.said.iter().any(defaulted), "{:?}", game.said);
}

/// **A field the save holds stays as it was saved**, under its name of today or a former one.
#[test]
fn a_field_the_save_holds_is_not_started_again() {
    let (mut game, everyone) = with_health_given(&Files::new());
    let ages: [(&str, Age); 2] = [
        ("under its name", |_| ()),
        ("under a former name", |fields| {
            let mut fields = fields.iter_mut();
            let armour = fields.find(|(name, _)| name == "armour");
            armour.expect("it had one").0 = "shield".into();
        }),
    ];
    let files = saying(&game.files, &[starting("SaveHealth", "armour", "50")]);
    let save = game.save();
    for (what, age) in ages {
        let save = aged(&save, "SaveHealth", age, 3);

        let mut game = Game::load(&save, &files, &[]);
        game.open(3);

        let held = everyone.map(|known| health(&game, known));
        assert_eq!(held, [HEALTH; 3], "{what}");
        assert_eq!(directed(&game, "start"), [], "{what}");
        assert_eq!(noted(&game.save()), ["start"], "{what}");
    }
}

/// **A field inside another value is started by its path**, the values beside it as saved.
#[test]
fn a_field_inside_a_value_is_started_by_its_path() {
    let (mut game, everyone) = with_health_given(&Files::new());
    let save = aged(
        &game.save(),
        "SaveHealth",
        |fields| {
            let mut fields = fields.iter_mut();
            let bounds = fields.find(|(name, _)| name == "bounds");
            let Some((_, Record::Struct { fields, .. })) = bounds else {
                panic!("it has bounds");
            };
            fields.retain(|(name, _)| name != "most");
        },
        3,
    );
    let start = starting("SaveHealth", "bounds.most", "50");

    let mut game = Game::load(&save, &saying(&game.files, &[start]), &[]);
    game.open(3);

    let expected = SaveHealth {
        bounds: SaveBounds {
            most: 50.0,
            ..HEALTH.bounds
        },
        ..HEALTH
    };
    assert_eq!(everyone.map(|known| health(&game, known)), [expected; 3]);
}

/// **An entity of a level keeps the value of its level**: where it stands, though the player
/// changed another field, and carried elsewhere, though the save holds it whole there.
#[test]
fn an_entity_of_a_level_keeps_its_levels_value() {
    let known = within(1, id(CRATE));
    let start = starting("SaveHealth", "armour", "50");
    // Whole as it left its level, and as that level had it.
    for (is_carried, whole) in [(false, 0), (true, 2)] {
        let mut game = Game::start(&files_with_health(7));
        let one = the(&game, known);
        let mut held = game.world.get_mut::<SaveHealth>(one).expect("it has one");
        held.points = 1.0;
        if is_carried {
            assert!(game.world.move_to_zone(one, None));
        }
        let save = aged(&game.save(), "SaveHealth", no_armour, whole);

        let today = saying(&files_with_health(5), std::slice::from_ref(&start));
        let mut game = Game::load(&save, &today, &[]);

        let expected = SaveHealth {
            points: 1.0,
            armour: 5,
            ..HEALTH
        };
        assert_eq!(health(&game, known), expected, "carried: {is_carried}");
        let both = |entry: &ReportEntry| entry.kind == ReportKind::BothChanged;
        assert!(!game.said.iter().any(both), "{:?}", game.said);
        assert_eq!(noted(&game.save()), ["start"], "carried: {is_carried}");
    }
}

/// **A component kept whole for a merge its check refuses is started too**: the player's whole is
/// what loads, its new field at the studio's value.
#[test]
fn a_component_kept_for_a_refused_merge_is_started_too() {
    let spanning = |least, greatest| {
        let span = SaveSpan {
            least,
            greatest,
            mark: 7,
        };
        move |world: &mut World| {
            let one = at(world, CRATE);
            world.add_component(one, span).expect("it had none");
        }
    };
    let files = Files::new();
    let mut game = Game::start(&files.editing(level_of(1), spanning(1.0, 5.0)));
    let known = within(1, id(CRATE));
    let one = the(&game, known);
    let mut span = game.world.get_mut::<SaveSpan>(one).expect("it has one");
    span.least = 4.0;
    let no_mark: Age = |fields| fields.retain(|(name, _)| name != "mark");
    let save = aged(&game.save(), "SaveSpan", no_mark, 1);
    let today = files.editing(level_of(1), spanning(1.0, 2.0));
    let start = starting("SaveSpan", "mark", "50");
    let marks = [&today, &saying(&today, &[start])].map(|files| {
        let game = Game::load(&save, files, &[]);
        let span = game.world.get::<SaveSpan>(the(&game, known));
        let span = span.expect("it has one");
        assert_eq!((span.least, span.greatest), (4.0, 5.0), "the player's");
        span.mark
    });

    assert_eq!(marks, [0, 50]);
}

/// What a creature carries on its back; its frame was a hull.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SaveShell {
    #[component(formerly = "hull")]
    frame: SaveBounds,
}

/// **A field inside a value saved under a former name is started all the same**, by its path of
/// today.
#[test]
fn a_field_inside_a_value_saved_under_a_former_name_is_started() {
    let mut game = Game::start(&Files::new());
    let shell = SaveShell {
        frame: HEALTH.bounds,
    };
    game.world.spawn((placed(0.0), Name::new("Made"), shell));
    let save = aged(
        &game.save(),
        "SaveShell",
        |fields| {
            let [(name, Record::Struct { fields, .. })] = &mut fields[..] else {
                panic!("it has a frame alone");
            };
            *name = "hull".into();
            fields.retain(|(name, _)| name != "most");
        },
        1,
    );
    let start = starting("SaveShell", "frame.most", "50");

    let game = Game::load(&save, &saying(&game.files, &[start]), &[]);

    assert_eq!(unmet(&game), []);
    let held = game.world.get::<SaveShell>(called(&game, "Made"));
    let frame = SaveBounds {
        most: 50.0,
        ..HEALTH.bounds
    };
    assert_eq!(held, Some(&SaveShell { frame }));
}

/// How a creature stands.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
enum SaveStance {
    #[default]
    Still,
    Guard {
        #[serde(default)]
        reach: f32,
        height: f32,
    },
}

/// How a creature fights.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SaveFighter {
    stance: SaveStance,
    spare: Option<SaveBounds>,
}

/// **A field of a variant or of a value the type starts without has nothing to start** where the
/// save lacks the whole of it; the one beside it that holds the variant is started.
#[test]
fn a_field_the_types_default_does_not_have_is_not_started() {
    let guard = |reach| SaveFighter {
        stance: SaveStance::Guard { reach, height: 2.0 },
        spare: Some(HEALTH.bounds),
    };
    let mut game = Game::start(&Files::new());
    for name in ["Old", "Older"] {
        game.world.spawn((placed(0.0), Name::new(name), guard(1.0)));
    }
    let save = game.save();
    let no_stance: Age = |fields| fields.retain(|(name, _)| name != "stance");
    let no_spare: Age = |fields| fields.retain(|(name, _)| name != "spare");
    let cases = [("stance.Guard.reach", no_stance), ("spare.most", no_spare)];
    for (path, age) in cases {
        let save = aged(&save, "SaveFighter", age, 2);
        let without = Game::load(&save, &game.files, &[]);
        let start = starting("SaveFighter", path, "50");

        let mut game = Game::load(&save, &saying(&game.files, &[start]), &[]);

        assert_eq!(unmet(&game), [], "{path}");
        assert_eq!(directed(&game, "start"), [], "{path}");
        for name in ["Old", "Older"] {
            let held = [&game, &without].map(|game| {
                let held = game.world.get::<SaveFighter>(called(game, name));
                *held.expect("it has one")
            });
            assert_eq!(held[0], held[1], "{path}");
        }
        assert_eq!(noted(&game.save()), ["start"], "{path}");
    }
    let no_reach: Age = |fields| {
        let stance = fields.iter_mut().find(|(name, _)| name == "stance");
        let Some((_, Record::Variant { payload, .. })) = stance else {
            panic!("it has a stance");
        };
        let VariantPayload::Struct(fields) = payload else {
            panic!("it is on guard");
        };
        fields.retain(|(name, _)| name != "reach");
    };
    let save = aged(&save, "SaveFighter", no_reach, 2);
    let start = starting("SaveFighter", "stance.Guard.reach", "50");

    let game = Game::load(&save, &saying(&game.files, &[start]), &[]);

    for name in ["Old", "Older"] {
        let held = game.world.get::<SaveFighter>(called(&game, name));
        assert_eq!(held, Some(&guard(50.0)), "{name}");
    }
}

/// **One carried out of its level is reported once**, though the save holds it whole twice: as it
/// is, and as its level had it.
#[test]
fn one_carried_elsewhere_is_reported_once() {
    let known = within(1, id(CRATE));
    let mut game = Game::start(&files_with_health(7));
    let one = the(&game, known);
    assert!(game.world.move_to_zone(one, None));
    let save = aged(&game.save(), "SaveHealth", no_armour, 2);
    let start = starting("SaveHealth", "armour", "50");

    let game = Game::load(&save, &saying(&files_with_health(5), &[start]), &[]);

    assert_eq!(
        directed(&game, "start"),
        [(Some(known), "SaveHealth", "armour")]
    );
}
