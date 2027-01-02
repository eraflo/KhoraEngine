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

//! A game save older than the code or the scripts: what its sheet holds is read
//! under today's names and types, and what fits nowhere is said.
//!
//! An older file is a real save with its names rewritten, as the build that
//! wrote it would have spelled them.

use std::collections::BTreeSet;

use khora_core::asset::AssetUUID;
use khora_core::script::ScriptValue;
use khora_data::ecs::{FieldKind, Name, PackedField, SemanticDomain, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, capture_subtree, compose_reporting, expand_reporting, lay_stamp, lay_stamp_at,
    prepare_game, read_save_file, write_save_file, LeafStep, LoadFailure, NoStamps,
    RemovedComponents, SaveRecord, Sheet, StampSource,
};
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::declared_components::{
    attach, declare, field, field_of, health_fields, set_field, with_fields,
};
use super::sheet_edits::{
    column, names_in, rename_component_in, rename_field_in, trait_mut, wholes,
};
use super::stamp_sample::{id, save as save_scene, Library};
use super::*;

/// The numbers of a hull; files wrote `armour` as `thickness`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Hull {
    #[serde(alias = "thickness")]
    pub armour: f32,
    pub weight: f32,
}

/// What drives a vessel; files wrote `Boiler` as `Steam`, its `pressure` as `heat`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum Engine {
    #[default]
    Idle,
    #[serde(alias = "Steam")]
    Boiler {
        #[serde(alias = "heat")]
        pressure: f32,
        fuel: f32,
    },
    Oars(u8),
}

/// A component renamed at every level: files wrote it as `OldVessel`, its `hull` as `life`.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial, formerly = "OldVessel")]
pub struct Vessel {
    #[component(formerly = "life")]
    pub hull: Hull,
    pub engine: Engine,
    pub crew: i64,
}

/// What a vessel owns; files wrote `coins` as `money`.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub struct Ledger {
    #[component(merge = "relative", formerly = "money")]
    pub coins: i64,
}

/// A level of two vessels, and what a game made of them.
struct Voyage {
    world: World,
    level: SceneRecord,
    ids: [PersistentId; 2],
}

/// A vessel as the level holds it.
fn moored() -> (Vessel, Ledger) {
    let vessel = Vessel {
        hull: Hull {
            armour: 1.0,
            weight: 2.0,
        },
        engine: Engine::Boiler {
            pressure: 3.0,
            fuel: 4.0,
        },
        crew: 5,
    };
    (vessel, Ledger { coins: 100 })
}

/// The level, each of its two vessels then changed by `play`.
fn voyage(play: impl Fn(&mut Vessel, &mut Ledger)) -> Voyage {
    let mut world = World::new();
    let vessels = ["Argo", "Beagle"].map(|name| {
        let (vessel, ledger) = moored();
        world.spawn((Transform::identity(), Name::new(name), vessel, ledger))
    });
    let ids = vessels.map(|entity| world.mark_authored(entity).expect("authored"));
    let level = capture_world(&world).expect("captures");
    for entity in vessels {
        let mut vessel = world.clone_component::<Vessel>(entity).expect("a vessel");
        let mut ledger = world.clone_component::<Ledger>(entity).expect("a ledger");
        play(&mut vessel, &mut ledger);
        assert!(world.set_component(entity, vessel));
        assert!(world.set_component(entity, ledger));
    }
    Voyage { world, level, ids }
}

impl Voyage {
    fn save(&self) -> SaveRecord {
        capture_save(&self.world, AssetUUID::new(), &self.level, &NoStamps)
            .unwrap_or_else(|e| panic!("the game does not save: {e}"))
    }

    /// One entry of `kind` for each vessel, at `path` of its `component`.
    fn each(&self, component: &str, path: &str, kind: &ReportKind) -> Vec<ReportEntry> {
        self.ids
            .map(|id| ReportEntry {
                entity: Some(id),
                component: Some(component.to_owned()),
                path: path.to_owned(),
                kind: kind.clone(),
            })
            .to_vec()
    }

    /// Asserts both vessels of `loaded` are those that were played.
    fn assert_came_back(&self, loaded: &World, context: &str) {
        for id in self.ids {
            let played = self.world.entity_with_id(id).expect("played");
            let back = loaded.entity_with_id(id).expect("loaded");
            let vessel = self.world.get::<Vessel>(played);
            assert_eq!(loaded.get::<Vessel>(back), vessel, "{context}");
            let ledger = self.world.get::<Ledger>(played);
            assert_eq!(loaded.get::<Ledger>(back), ledger, "{context}");
        }
    }
}

fn renamed(from: &str) -> ReportKind {
    ReportKind::Renamed {
        from: from.to_owned(),
    }
}

/// `report` in an order of its own: what is said counts, not when.
fn sorted(mut report: Vec<ReportEntry>) -> Vec<ReportEntry> {
    report.sort_by_key(|entry| format!("{entry:?}"));
    report
}

/// The game of `save` over `level`, and all that composing and loading it said.
fn try_load(
    level: &SceneRecord,
    save: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(World, Vec<ReportEntry>), LoadFailure> {
    let (record, mut report) = compose_reporting(level, save, stamps)?;
    let mut world = World::new();
    let applied = prepare_game(&mut world, &record)?.commit(&mut world, Identity::Keep);
    report.extend(applied.report.entries);
    Ok((world, sorted(report)))
}

/// `save` loaded over `level` from a file in every encoding; `check` is given each.
fn load_each(
    level: &SceneRecord,
    save: &SaveRecord,
    stamps: &dyn StampSource,
    check: impl Fn(&World, &[ReportEntry], &str),
) {
    for (name, encoding) in every_encoding() {
        let file = write_save_file(save, encoding).unwrap_or_else(|e| panic!("{name}: {e}"));
        let read = read_save_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (world, report) = try_load(level, &read, stamps)
            .unwrap_or_else(|e| panic!("{name}: the save does not load: {e}"));
        check(&world, &report, name);
    }
}

/// Why `save` does not load over `level`, from a file in every encoding.
fn refusals(level: &SceneRecord, save: &SaveRecord) -> Vec<LoadFailure> {
    every_encoding()
        .into_iter()
        .map(|(name, encoding)| {
            let file = write_save_file(save, encoding).unwrap_or_else(|e| panic!("{name}: {e}"));
            let read = read_save_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
            match try_load(level, &read, &NoStamps) {
                Ok((_, report)) => panic!("{name}: it loads, reporting {report:?}"),
                Err(failure) => failure,
            }
        })
        .collect()
}

/// Renames the variant `from` to `to` in the paths and the values of `sheet`,
/// returning how many times.
fn rename_variant_in(sheet: &mut Sheet, from: &str, to: &str) -> usize {
    let mut renamed = 0;
    for column in &mut sheet.traits {
        for step in &mut column.path.0 {
            if *step == LeafStep::Variant(from.to_owned()) {
                *step = LeafStep::Variant(to.to_owned());
                renamed += 1;
            }
        }
        for value in &mut column.values {
            if let Record::Variant { variant, .. } = value {
                if variant == from {
                    *variant = to.to_owned();
                    renamed += 1;
                }
            }
        }
    }
    renamed
}

/// The play that touches a value at every depth of a vessel.
fn every_depth(vessel: &mut Vessel, ledger: &mut Ledger) {
    vessel.hull.armour = 11.0;
    vessel.hull.weight = 12.0;
    vessel.engine = Engine::Boiler {
        pressure: 13.0,
        fuel: 4.0,
    };
    vessel.crew = 15;
    ledger.coins = 70;
}

/// A save of today's names reads as it is: nothing is adapted, nothing is said.
#[test]
fn a_save_of_today_is_read_without_a_word() {
    let voyage = voyage(every_depth);
    load_each(
        &voyage.level,
        &voyage.save(),
        &NoStamps,
        |world, report, name| {
            voyage.assert_came_back(world, name);
            assert_eq!(report, [], "{name}");
        },
    );
}

/// A field renamed since the save, at the root of its component, in a struct
/// or in a variant, gives its value to today's; each is said once per entity.
#[test]
fn a_renamed_field_keeps_the_value_the_game_gave_it() {
    let voyage = voyage(every_depth);
    // The former name, today's, how many columns pass by it, and where it is.
    let cases = [
        ("life", "hull", 2, "hull"),
        ("thickness", "armour", 1, "hull.armour"),
        ("heat", "pressure", 1, "engine.Boiler.pressure"),
    ];
    for (former, today, columns, path) in cases {
        let mut save = voyage.save();
        let count = rename_field_in(&mut save.sheet, "Vessel", today, former);
        assert_eq!(count, columns, "`{today}` is in the paths of the sheet");
        load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
            let context = format!("{name}: `{former}`");
            voyage.assert_came_back(world, &context);
            let expected = sorted(voyage.each("Vessel", path, &renamed(former)));
            assert_eq!(report, expected, "{context}");
        });
    }
}

/// A variant renamed since the save is found under its former name, on the way
/// to a value and as the value itself.
#[test]
fn a_renamed_variant_keeps_the_value_the_game_gave_it() {
    let tuned = voyage(every_depth);
    let mut switched = voyage(|vessel, _| {
        vessel.engine = Engine::Boiler {
            pressure: 13.0,
            fuel: 14.0,
        };
    });
    // The level's engine was idle: the whole boiler is the value.
    let mut idle = World::new();
    apply(&mut idle, &switched.level, Identity::Keep).expect("loads");
    for id in switched.ids {
        let vessel = idle.entity_with_id(id).expect("a vessel");
        idle.get_mut::<Vessel>(vessel).expect("a vessel").engine = Engine::Idle;
    }
    switched.level = capture_world(&idle).expect("captures");

    for (voyage, at) in [(&tuned, "engine.Boiler.pressure"), (&switched, "engine")] {
        let mut save = voyage.save();
        trait_mut(&mut save.sheet, "Vessel", at);
        assert!(rename_variant_in(&mut save.sheet, "Boiler", "Steam") > 0);
        load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
            let context = format!("{name}: at `{at}`");
            voyage.assert_came_back(world, &context);
            let expected = sorted(voyage.each("Vessel", "engine.Boiler", &renamed("Steam")));
            assert_eq!(report, expected, "{context}");
        });
    }
}

/// A renamed component takes all of its values along, and says so once per
/// entity however many of them the game changed.
#[test]
fn a_renamed_component_keeps_every_value_the_game_gave_it() {
    let voyage = voyage(every_depth);
    let mut save = voyage.save();
    let columns = rename_component_in(&mut save.sheet, "Vessel", "OldVessel");
    assert_eq!(columns, 4, "armour, weight, pressure and crew");
    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        voyage.assert_came_back(world, name);
        let expected = sorted(voyage.each("Vessel", "", &renamed("OldVessel")));
        assert_eq!(report, expected, "{name}");
    });
}

/// A save older than every rename at once, each found through the others.
#[test]
fn every_rename_at_once_is_followed() {
    let voyage = voyage(every_depth);
    let mut save = voyage.save();
    for (today, former) in [
        ("hull", "life"),
        ("armour", "thickness"),
        ("pressure", "heat"),
    ] {
        rename_field_in(&mut save.sheet, "Vessel", today, former);
    }
    rename_field_in(&mut save.sheet, "Ledger", "coins", "money");
    rename_variant_in(&mut save.sheet, "Boiler", "Steam");
    rename_component_in(&mut save.sheet, "Vessel", "OldVessel");
    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        voyage.assert_came_back(world, name);
        let expected = [
            ("Vessel", "", "OldVessel"),
            ("Vessel", "hull", "life"),
            ("Vessel", "hull.armour", "thickness"),
            ("Vessel", "engine.Boiler", "Steam"),
            ("Vessel", "engine.Boiler.pressure", "heat"),
            ("Ledger", "coins", "money"),
        ];
        let expected = expected
            .iter()
            .flat_map(|(component, path, from)| voyage.each(component, path, &renamed(from)));
        assert_eq!(report, sorted(expected.collect()), "{name}");
    });
}

/// A value that adds up is found under its former name on both of its sides:
/// what the game spent is taken from what the level holds since.
#[test]
fn a_renamed_value_still_adds_up() {
    let voyage = voyage(|_, ledger| ledger.coins = 70);
    let mut save = voyage.save();
    assert_eq!(
        trait_mut(&mut save.sheet, "Ledger", "coins").was.len(),
        2,
        "what the game counted from"
    );
    rename_field_in(&mut save.sheet, "Ledger", "coins", "money");

    let mut patched = World::new();
    apply(&mut patched, &voyage.level, Identity::Keep).expect("loads");
    for id in voyage.ids {
        let vessel = patched.entity_with_id(id).expect("a vessel");
        patched.get_mut::<Ledger>(vessel).expect("a ledger").coins = 150;
    }
    let level = capture_world(&patched).expect("captures");

    load_each(&level, &save, &NoStamps, |world, report, name| {
        for id in voyage.ids {
            let vessel = world.entity_with_id(id).expect("a vessel");
            let ledger = world.get::<Ledger>(vessel);
            assert_eq!(ledger, Some(&Ledger { coins: 120 }), "{name}");
        }
        let expected = sorted(voyage.each("Ledger", "coins", &renamed("money")));
        assert_eq!(report, expected, "{name}: said once, not for each side");
    });
}

/// What a rename moved in the level is under today's name: the game's value
/// is still the one kept over it, and the two are said to disagree.
#[test]
fn a_renamed_value_the_level_moved_too_is_a_disagreement() {
    let voyage = voyage(|vessel, _| vessel.hull.armour = 11.0);
    let mut save = voyage.save();
    rename_field_in(&mut save.sheet, "Vessel", "hull", "life");
    let mut patched = World::new();
    apply(&mut patched, &voyage.level, Identity::Keep).expect("loads");
    for id in voyage.ids {
        let vessel = patched.entity_with_id(id).expect("a vessel");
        let mut vessel = patched.get_mut::<Vessel>(vessel).expect("a vessel");
        vessel.hull.armour = 21.0;
        vessel.hull.weight = 22.0;
    }
    let level = capture_world(&patched).expect("captures");

    load_each(&level, &save, &NoStamps, |world, report, name| {
        for id in voyage.ids {
            let vessel = world.entity_with_id(id).expect("a vessel");
            let hull = world.get::<Vessel>(vessel).expect("a vessel").hull;
            let expected = Hull {
                armour: 11.0,
                weight: 22.0,
            };
            assert_eq!(hull, expected, "{name}");
        }
        let mut expected = voyage.each("Vessel", "hull", &renamed("life"));
        expected.extend(voyage.each("Vessel", "hull.armour", &ReportKind::BothChanged));
        assert_eq!(report, sorted(expected), "{name}");
    });
}

/// A rewriting of a sheet, and how many names it changed.
type Rewrite = fn(&mut Sheet) -> usize;

/// A value whose field or variant is gone is dropped and said, once per
/// entity; the level's own values stay, and every other value of the game's is in.
#[test]
fn a_value_whose_place_is_gone_leaves_the_levels() {
    let voyage = voyage(every_depth);
    let cases: [(&str, &str, Rewrite); 4] = [
        ("hull.plating", "hull.armour", |sheet| {
            rename_field_in(sheet, "Vessel", "armour", "plating")
        }),
        ("engine.Boiler.steam", "engine.Boiler.pressure", |sheet| {
            rename_field_in(sheet, "Vessel", "pressure", "steam")
        }),
        ("engine.Sail.pressure", "engine.Boiler.pressure", |sheet| {
            rename_variant_in(sheet, "Boiler", "Sail")
        }),
        ("sailors", "crew", |sheet| {
            rename_field_in(sheet, "Vessel", "crew", "sailors")
        }),
    ];
    let (moored, _) = moored();
    for (gone, today, rewrite) in cases {
        let mut save = voyage.save();
        assert_eq!(rewrite(&mut save.sheet), 1, "`{today}` is one column");
        load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
            let context = format!("{name}: `{gone}`: {report:?}");
            assert_eq!(report.len(), 2, "once per entity: {context}");
            for id in voyage.ids {
                let entry = report.iter().find(|entry| entry.entity == Some(id));
                let entry = entry.unwrap_or_else(|| panic!("{context}"));
                assert_eq!(entry.kind, ReportKind::Dropped, "{context}");
                assert_eq!(entry.component.as_deref(), Some("Vessel"), "{context}");
                // The place it names is in the file, up to where today's code stops.
                assert!(!entry.path.is_empty(), "{context}");
                assert!(gone.starts_with(&entry.path), "{context}");

                let mut expected = Vessel::default();
                every_depth(&mut expected, &mut Ledger::default());
                match today {
                    "hull.armour" => expected.hull.armour = moored.hull.armour,
                    "crew" => expected.crew = moored.crew,
                    _ => expected.engine = moored.engine,
                }
                let vessel = world.entity_with_id(id).expect("a vessel");
                assert_eq!(world.get::<Vessel>(vessel), Some(&expected), "{context}");
            }
        });
    }
}

/// The game tuned an engine its author has replaced since: a variant today's code
/// knows is the level's to choose, which is said apart from one that is gone.
#[test]
fn a_value_in_a_variant_the_level_left_has_nowhere_to_go() {
    let voyage = voyage(|vessel, _| {
        vessel.engine = Engine::Boiler {
            pressure: 13.0,
            fuel: 4.0,
        };
    });
    let mut patched = World::new();
    apply(&mut patched, &voyage.level, Identity::Keep).expect("loads");
    for id in voyage.ids {
        let vessel = patched.entity_with_id(id).expect("a vessel");
        patched.get_mut::<Vessel>(vessel).expect("a vessel").engine = Engine::Oars(6);
    }
    let level = capture_world(&patched).expect("captures");

    let save = voyage.save();
    let mut older = save.clone();
    assert_eq!(rename_variant_in(&mut older.sheet, "Boiler", "Steam"), 1);
    for (what, save) in [("today's name", &save), ("its older name", &older)] {
        load_each(&level, save, &NoStamps, |world, report, name| {
            let context = format!("{name}, by {what}");
            if what == "today's name" {
                let place = "engine.Boiler.pressure";
                let gone = voyage.each("Vessel", place, &ReportKind::RemovedFromScene);
                assert_eq!(report, sorted(gone), "{context}");
            }
            for id in voyage.ids {
                let of_vessel = report.iter().filter(|entry| entry.entity == Some(id));
                let kinds: Vec<&ReportKind> = of_vessel
                    .map(|entry| &entry.kind)
                    .filter(|kind| !matches!(kind, ReportKind::Renamed { .. }))
                    .collect();
                assert_eq!(kinds, [&ReportKind::RemovedFromScene], "{context}");
                let vessel = world.entity_with_id(id).expect("a vessel");
                let engine = world.get::<Vessel>(vessel).expect("a vessel").engine;
                assert_eq!(engine, Engine::Oars(6), "{context}");
            }
        });
    }
}

/// An engine the game put in whole, of a variant that is gone, is dropped: the
/// level's own engine stays, and so does all else the game did.
#[test]
fn a_whole_variant_that_is_gone_is_dropped() {
    let voyage = voyage(|vessel, _| {
        vessel.engine = Engine::Oars(6);
        vessel.crew = 15;
    });
    let mut save = voyage.save();
    trait_mut(&mut save.sheet, "Vessel", "engine");
    assert_eq!(rename_variant_in(&mut save.sheet, "Oars", "Sail"), 2);
    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        assert_eq!(report.len(), 2, "{name}: once per entity: {report:?}");
        for entry in report {
            assert_eq!(entry.kind, ReportKind::Dropped, "{name}: {report:?}");
            assert!(entry.path.starts_with("engine"), "{name}: {report:?}");
        }
        for id in voyage.ids {
            let vessel = world.entity_with_id(id).expect("a vessel");
            let vessel = world.get::<Vessel>(vessel).expect("a vessel");
            assert_eq!(vessel.engine, moored().0.engine, "{name}");
            assert_eq!(vessel.crew, 15, "{name}");
        }
    });
}

/// A number whose field takes another type now is converted without loss, and
/// said; the level that did not move it is not said to disagree.
#[test]
fn a_number_whose_type_changed_is_widened() {
    let voyage = voyage(|vessel, _| vessel.hull.armour = 7.0);
    let mut save = voyage.save();
    for value in &mut trait_mut(&mut save.sheet, "Vessel", "hull.armour").values {
        *value = Record::I64(7);
    }
    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        voyage.assert_came_back(world, name);
        let expected = sorted(voyage.each("Vessel", "hull.armour", &ReportKind::Widened));
        assert_eq!(report, expected, "{name}");
    });
}

/// A value its field cannot read at all fails the load, naming its component,
/// as it does in a scene: a wrong value is never taken for no change.
#[test]
fn a_value_its_field_cannot_read_refuses_the_save() {
    let voyage = voyage(every_depth);
    let mut save = voyage.save();
    let armour = trait_mut(&mut save.sheet, "Vessel", "hull.armour");
    armour.values[1] = Record::Str("thick".to_owned());
    for failure in refusals(&voyage.level, &save) {
        let message = &failure.message;
        assert!(message.contains("Vessel"), "not named: {message}");
    }
}

/// The values of a retired component are skipped, said once per entity, and
/// the rest of the save is in.
#[test]
fn a_retired_components_values_are_skipped() {
    let voyage = voyage(every_depth);
    let mut save = voyage.save();
    for step in ["module", "behavior"] {
        for id in voyage.ids {
            let was = Record::Str("a".to_owned());
            let now = Record::Str("b".to_owned());
            save.sheet
                .traits
                .push(column("Script", &[step], id, &was, now));
        }
    }
    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        voyage.assert_came_back(world, name);
        let expected = sorted(voyage.each("Script", "", &ReportKind::Retired));
        assert_eq!(report, expected, "{name}");
    });
}

/// A component no one knows refuses the whole save, by its name: loaded
/// without it, the next save would lose what the game did.
#[test]
fn a_component_no_one_knows_refuses_the_save() {
    let voyage = voyage(every_depth);
    let mut save = voyage.save();
    rename_component_in(&mut save.sheet, "Vessel", "Submarine");
    for failure in refusals(&voyage.level, &save) {
        let message = &failure.message;
        assert!(message.contains("Submarine"), "not named: {message}");
    }
}

/// What the game removed is named by its component's former name: it is gone all the same.
#[test]
fn a_renamed_component_the_game_removed_stays_removed() {
    let voyage = voyage(|_, _| {});
    let mut save = voyage.save();
    assert!(save.sheet.is_empty());
    save.sheet.removed.push(RemovedComponents {
        entity: voyage.ids[0],
        components: vec!["OldVessel".to_owned()],
    });
    load_each(&voyage.level, &save, &NoStamps, |world, _, name| {
        let [first, second] = voyage
            .ids
            .map(|id| world.entity_with_id(id).expect("loaded"));
        assert_eq!(world.get::<Vessel>(first), None, "{name}");
        assert_eq!(world.get::<Vessel>(second), Some(&moored().0), "{name}");
        assert!(world.get::<Ledger>(first).is_some(), "{name}");
    });
}

/// A whole component, on an entity the game made or gave it to, is read under
/// today's names as well.
#[test]
fn a_component_the_game_added_is_read_under_todays_names() {
    let mut voyage = voyage(|_, _| {});
    let bare = voyage
        .world
        .spawn((Transform::identity(), Name::new("Raft")));
    let bare_id = voyage.world.mark_authored(bare).expect("authored");
    voyage.level = capture_world(&voyage.world).expect("captures");
    let (vessel, _) = moored();
    let world = &mut voyage.world;
    world.add_component(bare, vessel.clone()).expect("attaches");
    let made = world.spawn((Transform::identity(), vessel.clone()));
    let mut save = voyage.save();
    let made_id = id(&voyage.world, made);
    assert_eq!(
        rename_component_in(&mut save.sheet, "Vessel", "OldVessel"),
        2
    );
    assert_eq!(
        rename_field_in(&mut save.sheet, "OldVessel", "hull", "life"),
        2
    );

    load_each(&voyage.level, &save, &NoStamps, |world, report, name| {
        let mut expected = Vec::new();
        for id in [bare_id, made_id] {
            let vessel_of = world.entity_with_id(id).expect("loaded");
            assert_eq!(world.get::<Vessel>(vessel_of), Some(&vessel), "{name}");
            for (path, from) in [("", "OldVessel"), ("hull", "life")] {
                expected.push(ReportEntry {
                    entity: Some(id),
                    component: Some("Vessel".to_owned()),
                    path: path.to_owned(),
                    kind: renamed(from),
                });
            }
        }
        assert_eq!(report, sorted(expected), "{name}");
    });
}

/// An imprint's own differences are read the same way: in a scene laid by an
/// author, and in a save for an imprint the game made.
#[test]
fn an_older_imprint_is_read_under_todays_names() {
    let mut stamp = World::new();
    let (vessel, ledger) = moored();
    let root = stamp.spawn((Transform::identity(), Name::new("Ship"), vessel, ledger));
    stamp.mark_authored(root).expect("authored");
    let uuid = AssetUUID::new();
    let record = capture_subtree(&stamp, root).expect("captures");
    let library = Library::default().with(uuid, record);
    let play = |world: &mut World, ship: EntityId| {
        world.get_mut::<Vessel>(ship).expect("a vessel").hull.armour = 11.0;
        world.get_mut::<Ledger>(ship).expect("a ledger").coins = 70;
    };
    let age = |sheet: &mut Sheet| {
        assert_eq!(names_in(sheet), BTreeSet::from(["Ledger", "Vessel"]));
        rename_field_in(sheet, "Vessel", "hull", "life");
        rename_field_in(sheet, "Ledger", "coins", "money");
        rename_component_in(sheet, "Vessel", "OldVessel");
    };
    let expected = |ship| {
        let entries = [
            ("Vessel", "", "OldVessel"),
            ("Vessel", "hull", "life"),
            ("Ledger", "coins", "money"),
        ];
        let entries = entries.map(|(component, path, from)| ReportEntry {
            entity: Some(ship),
            component: Some(component.to_owned()),
            path: path.to_owned(),
            kind: renamed(from),
        });
        sorted(entries.to_vec())
    };
    let assert_played = |world: &World, ship, context: &str| {
        let ship = world.entity_with_id(ship).expect("the ship loads");
        let hull = world.get::<Vessel>(ship).expect("a vessel").hull;
        assert_eq!((hull.armour, hull.weight), (11.0, 2.0), "{context}");
        let ledger = world.get::<Ledger>(ship);
        assert_eq!(ledger, Some(&Ledger { coins: 70 }), "{context}");
    };

    let mut world = World::new();
    let ship = lay_stamp(&mut world, uuid, &library).expect("instantiates");
    play(&mut world, ship);
    let ship = id(&world, ship);
    let mut scene = save_scene(&world, &library);
    age(&mut scene.imprints[0].sheet);
    for (name, encoding) in every_encoding() {
        let scene = through(&scene, name, encoding);
        let (expanded, report) = expand_reporting(&scene, &library)
            .unwrap_or_else(|e| panic!("{name}: the scene does not expand: {e}"));
        assert_eq!(sorted(report), expected(ship), "{name}");
        let mut loaded = World::new();
        apply(&mut loaded, &expanded, Identity::Keep).expect("loads");
        assert_played(&loaded, ship, name);
    }

    let mut world = World::new();
    world.spawn(Name::new("Level"));
    let level = capture_world(&world).expect("captures");
    let ship = world.reserver().reserve();
    lay_stamp_at(&mut world, ship, uuid, &library).expect("instantiates");
    play(&mut world, ship);
    let ship = id(&world, ship);
    let mut save =
        capture_save(&world, AssetUUID::new(), &level, &library).expect("the game saves");
    age(&mut save.imprints[0].sheet);
    load_each(&level, &save, &library, |world, report, name| {
        assert_eq!(report, expected(ship), "{name}");
        assert_played(world, ship, name);
    });
}

/// Two guards whose script holds `Health`, `current` brought to 40 by the
/// game: their level, their save and their ids.
fn guarded() -> (SceneRecord, SaveRecord, [PersistentId; 2]) {
    let mut world = World::new();
    declare(
        &mut world,
        "Health",
        SemanticDomain::Physics,
        health_fields(),
    );
    let post = world.spawn((Transform::identity(), Name::new("Post")));
    world.mark_authored(post).expect("authored");
    let guards = [80, 90].map(|current| {
        let guard = world.spawn((Transform::identity(), Name::new("Guard")));
        let health = with_fields(&[
            ("current", ScriptValue::Int(current)),
            ("target", ScriptValue::Entity(post)),
        ]);
        attach(&mut world, guard, "Health", health);
        guard
    });
    let ids = guards.map(|guard| world.mark_authored(guard).expect("authored"));
    let level = capture_world(&world).expect("captures");
    for guard in guards {
        set_field(&mut world, guard, "Health", "current", ScriptValue::Int(40));
        world.get_mut::<Name>(guard).expect("named").0 = "Wounded".to_owned();
    }
    let save = capture_save(&world, AssetUUID::new(), &level, &NoStamps).expect("saves");
    (level, save, ids)
}

/// `level` opened and saved again under a script that declares `Health` with `fields`.
fn redeclared(level: &SceneRecord, fields: Vec<PackedField>) -> SceneRecord {
    let mut world = World::new();
    declare(&mut world, "Health", SemanticDomain::Physics, fields);
    apply(&mut world, level, Identity::Keep).expect("the scene opens");
    capture_world(&world).expect("the scene captures")
}

/// `Health`'s fields, its `current` replaced by `fields`.
fn health_with(fields: Vec<PackedField>) -> Vec<PackedField> {
    let others = health_fields()
        .into_iter()
        .filter(|field| field.name != "current");
    fields.into_iter().chain(others).collect()
}

/// A script that took a field away, renamed it or gave it another type drops
/// what the game had put there, and says so; the rest of the save is in.
#[test]
fn a_value_a_script_has_no_field_for_is_dropped() {
    let (level, save, ids) = guarded();
    let hp = || field("hp", FieldKind::Int, ScriptValue::Int(7));
    let flag = || field("current", FieldKind::Bool, ScriptValue::Bool(true));
    let cases = [
        ("taken away", health_with(Vec::new()), None),
        (
            "renamed",
            health_with(vec![hp()]),
            Some(("hp", ScriptValue::Int(7))),
        ),
        (
            "of another type",
            health_with(vec![flag()]),
            Some(("current", ScriptValue::Bool(true))),
        ),
    ];
    for (what, fields, expected) in cases {
        let level = redeclared(&level, fields);
        load_each(&level, &save, &NoStamps, |world, report, name| {
            let context = format!("{name}, {what}");
            let dropped = sorted(
                ids.map(|id| ReportEntry {
                    entity: Some(id),
                    component: Some("Health".to_owned()),
                    path: "current".to_owned(),
                    kind: ReportKind::Dropped,
                })
                .to_vec(),
            );
            assert_eq!(report, dropped, "{context}");
            for id in ids {
                let guard = world.entity_with_id(id).expect("loaded");
                if let Some((field, value)) = &expected {
                    let held = field_of(world, guard, "Health", field);
                    assert_eq!(held.as_ref(), Some(value), "{context}: the level's");
                }
                let max = field_of(world, guard, "Health", "max");
                assert_eq!(max, Some(ScriptValue::Int(100)), "{context}");
                assert_eq!(
                    world.get::<Name>(guard).map(Name::as_str),
                    Some("Wounded"),
                    "{context}"
                );
            }
        });
    }
}

/// An `int` a script made a `float` keeps what the game gave it, converted.
#[test]
fn a_script_field_made_a_float_keeps_the_games_value() {
    let (level, save, ids) = guarded();
    let float = field("current", FieldKind::Float, ScriptValue::Float(100.0));
    let level = redeclared(&level, health_with(vec![float]));
    load_each(&level, &save, &NoStamps, |world, report, name| {
        for id in ids {
            let guard = world.entity_with_id(id).expect("loaded");
            assert_eq!(
                field_of(world, guard, "Health", "current"),
                Some(ScriptValue::Float(40.0)),
                "{name}"
            );
            let of_guard: Vec<(&str, &ReportKind)> = report
                .iter()
                .filter(|entry| entry.entity == Some(id))
                .map(|entry| (entry.path.as_str(), &entry.kind))
                .collect();
            // The digest of the `int` below may not be the `float`'s: said or not,
            // the value kept is the game's.
            assert!(
                of_guard.contains(&("current", &ReportKind::Widened)),
                "{name}"
            );
            assert!(
                of_guard.iter().all(|(path, _)| *path == "current"),
                "{name}: {of_guard:?}"
            );
        }
    });
}

/// `record` without the component `name`, nor its declaration.
fn without_component(record: &SceneRecord, name: &str) -> SceneRecord {
    let mut record = record.clone();
    for page in &mut record.pages {
        if let Some(index) = page.components.iter().position(|held| held == name) {
            page.components.remove(index);
            page.columns.remove(index);
        }
    }
    record.declared.retain(|declared| declared.name != name);
    record
}

/// A script component the level's author took out since is one the save still
/// declares: its values have nowhere to go, which is said, and the game loads.
#[test]
fn a_script_component_the_level_lost_is_reported() {
    let (level, save, ids) = guarded();
    let declared: Vec<&str> = save
        .sheet
        .declared
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(declared, ["Health"], "the sheet says what its columns name");
    let level = without_component(&level, "Health");
    load_each(&level, &save, &NoStamps, |world, report, name| {
        let gone = ids.map(|id| ReportEntry {
            entity: Some(id),
            component: Some("Health".to_owned()),
            path: String::new(),
            kind: ReportKind::RemovedFromScene,
        });
        assert_eq!(report, sorted(gone.to_vec()), "{name}");
        for id in ids {
            let guard = world.entity_with_id(id).expect("loaded");
            assert_eq!(field_of(world, guard, "Health", "current"), None, "{name}");
            let named = world.get::<Name>(guard).map(Name::as_str);
            assert_eq!(named, Some("Wounded"), "{name}");
        }
    });
}

/// A script component neither the level nor the save declares refuses the save, by its name.
#[test]
fn a_script_component_nothing_declares_refuses_the_save() {
    let (level, mut save, _) = guarded();
    let level = without_component(&level, "Health");
    save.sheet.declared.clear();
    for whole in wholes(&save.sheet) {
        assert!(whole.declared.is_empty(), "nothing else declares it");
    }
    for failure in refusals(&level, &save) {
        let message = &failure.message;
        assert!(message.contains("Health"), "not named: {message}");
    }
}
