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

//! What the player took from one place to another, the level it came from edited since by its
//! author: the edit is there, where the player put it.

use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SerializationGoal;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    ComponentKey, ComponentProvenance, FieldKind, Imprint, Light, Member, PackedField,
    PackedLayout, RuntimeComponentDecl, SemanticDomain, World,
};

use super::authors::{
    arrive_told, authored, carry, disagreed, edit_with, known_in, live, name_of, reloaded, retitle,
};
use super::rig::{placed, zone_of_level, Journey};
use super::saved::{assert_same_game, in_the_house, loaded, one_of, save, HOUSE};
use crate::stamped_project::{asset, edited, rename, stamp_bytes, TURRET};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const FORT: &str = "levels/fort.kscene";

/// Returns the zone of the level at `path`, the game itself for that of the house.
fn place_of(path: &str) -> Option<ZoneId> {
    (path != HOUSE).then(|| zone_of_level(path))
}

/// Returns a game in the house, a wood and a town, the first tree of `from` taken to `to` and
/// walked to 10 there, `left` then left in that order.
fn with_a_crate(from: &str, to: &str, left: &[&str]) -> Journey {
    let mut journey = in_the_house(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let tree = one_of(&journey, place_of(from), "Tree 1");
    carry(&mut journey, tree, place_of(to));
    journey.walk(tree, 10.0);
    for path in left {
        journey.leave(path);
    }
    journey
}

/// Which places are left as a game is saved, in which order.
const LEFT: [&[&str]; 5] = [&[], &[WOOD], &[TOWN], &[WOOD, TOWN], &[TOWN, WOOD]];

/// **What an author changes of what went to another place reaches it there**, every place it may
/// come from or go to, open or left: at the load, or once that place opens. It stands where the
/// player put it, and what both changed is told once.
#[test]
fn a_patch_reaches_an_entity_that_changed_zone() {
    let places = [HOUSE, WOOD, TOWN];
    let pairs = places.iter().flat_map(|from| places.map(|to| (*from, to)));
    for (from, to) in pairs.filter(|(from, to)| from != to) {
        for left in LEFT {
            let context = format!("from {from} to {to}, {left:?} left");
            let mut journey = with_a_crate(from, to, left);
            let known = match place_of(from) {
                Some(_) => known_in(from, 1),
                None => PersistentId::authored(1),
            };
            let file = save(&mut journey, Some(HOUSE));
            journey.levels.edit(from, |world| {
                retitle(world, 1, "Oak");
                let tree = authored(world, 1);
                assert!(world.set_component(tree, placed(200.0)));
            });

            let (mut again, report) = reloaded(&journey, &file, Some(HOUSE));
            let mut told = disagreed(&report);
            for path in left {
                let report = arrive_told(&mut again, path);
                told.extend(disagreed(&report));
            }

            assert_eq!(again.called("Oak"), [live(&again, known)], "{context}");
            let oak = one_of(&again, place_of(to), "Oak");
            assert_eq!(again.x(oak), 10.0, "{context}");
            assert_eq!(told, [known], "{context}");
            let trees = again.called("Tree 1").into_iter();
            let zones = trees.map(|one| again.engine.world.zone_of(one));
            assert!(
                zones.into_iter().all(|zone| zone != place_of(from)),
                "{context}"
            );
            let file = save(&mut again, Some(HOUSE));
            let (mut last, report) = reloaded(&again, &file, Some(HOUSE));
            assert_eq!(report.entries, [], "{context}");
            assert_same_game(&mut last, &mut again, &context);
        }
    }
}

/// **A place left catches up whom it holds as it opens**, no save between: the level they came
/// from was edited while both were left.
#[test]
fn a_zone_left_catches_up_whom_it_holds_as_it_opens() {
    for left in [[WOOD, TOWN], [TOWN, WOOD]] {
        let mut journey = with_a_crate(WOOD, TOWN, &left);
        journey.levels.edit(WOOD, |world| retitle(world, 1, "Oak"));

        let report = arrive_told(&mut journey, TOWN);

        assert_eq!(name_of(&journey, known_in(WOOD, 1)), "Oak", "{left:?}");
        assert_eq!(report.entries, [], "{left:?}");
        assert_eq!(journey.x(journey.the("Oak")), 10.0, "{left:?}");
        journey.arrive(WOOD);
        journey.the("Oak");
        // Left and come back to again, there is nothing more to catch up.
        journey.leave(TOWN);
        let report = arrive_told(&mut journey, TOWN);
        assert_eq!(report.entries, [], "{left:?}");
        assert_eq!(journey.x(journey.the("Oak")), 10.0, "{left:?}");
    }
}

/// **One patch after another reaches what changed place**, a load and a save between them.
#[test]
fn two_patches_in_a_row_reach_what_changed_place() {
    let town = Some(zone_of_level(TOWN));
    for left in LEFT {
        let mut journey = with_a_crate(WOOD, TOWN, left);
        let first = save(&mut journey, Some(HOUSE));
        journey.levels.edit(WOOD, |world| retitle(world, 1, "Oak"));
        let mut again = loaded(&journey, &first, Some(HOUSE));
        let second = save(&mut again, Some(HOUSE));
        journey.levels.edit(WOOD, |world| {
            retitle(world, 1, "Elm");
            let tree = authored(world, 1);
            world.add_component(tree, Light::point()).expect("unlit");
        });

        let mut last = loaded(&again, &second, Some(HOUSE));

        for path in left {
            last.arrive(path);
        }
        assert_eq!(name_of(&last, known_in(WOOD, 1)), "Elm", "{left:?}");
        let elm = one_of(&last, town, "Elm");
        let is_lit = last.engine.world.get::<Light>(elm).is_some();
        assert_eq!((last.x(elm), is_lit), (10.0, true), "{left:?}");
    }
}

/// **A component an author puts on or takes off what went elsewhere is put on or taken off
/// there**; one the player put on stays.
#[test]
fn a_component_put_on_or_taken_off_reaches_what_changed_place() {
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    for left in LEFT {
        let mut journey = in_the_house(&[WOOD, TOWN]);
        for path in [WOOD, TOWN] {
            journey.arrive(path);
        }
        for name in ["Tree 1", "Tree 2", "Lamp"] {
            let one = journey.the_one_of(wood, name);
            carry(&mut journey, one, Some(town));
        }
        let lit = live(&journey, known_in(WOOD, 2));
        (journey.world().add_component(lit, Light::point())).expect("unlit");
        for path in left {
            journey.leave(path);
        }
        let file = save(&mut journey, Some(HOUSE));
        journey.levels.edit(WOOD, |world| {
            let [tree, lamp] = [1, 4].map(|n| authored(world, n));
            world.add_component(tree, Light::point()).expect("unlit");
            assert!(world.remove_component::<Light>(lamp).is_ok(), "lit");
        });

        let mut again = loaded(&journey, &file, Some(HOUSE));
        for path in left {
            again.arrive(path);
        }

        let there = [1, 2, 4].map(|n| live(&again, known_in(WOOD, n)));
        let world = &again.engine.world;
        let lit = there.map(|one| world.get::<Light>(one).is_some());
        assert_eq!(lit, [true, true, false], "{left:?}");
        let zones = there.map(|one| world.zone_of(one));
        assert_eq!(zones, [Some(town); 3], "{left:?}");
    }
}

/// Declares `Tank` in `world`, holding two numbers, `fuel` and `load`.
fn tank(world: &mut World) -> ComponentKey {
    if let Some(key) = world.components().key_named("Tank") {
        return key;
    }
    let fields = ["fuel", "load"].map(|name| PackedField {
        name: name.to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    });
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: "Tank".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(fields.into()).expect("a valid layout"),
    });
    declared.expect("`Tank` registers")
}

/// **What a script declares is caught up field by field**, as any component is.
#[test]
fn a_field_a_script_declares_reaches_what_changed_place() {
    let mut journey = in_the_house(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        let key = tank(world);
        let tree = authored(world, 1);
        let full = ["fuel", "load"].map(|name| (name.to_owned(), ScriptValue::Int(5)));
        let given = world.add_runtime_component(tree, key, &ScriptValue::Struct(full.into()));
        given.expect("it had none");
    });
    let set = |world: &mut World, tree, field, value| {
        let key = tank(world);
        let mut row = world.row_mut(tree, key).expect("it has a tank");
        let set = row.set_field(field, &ScriptValue::Int(value));
        set.expect("a number");
    };
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let tree = live(&journey, known_in(WOOD, 1));
    carry(&mut journey, tree, Some(zone_of_level(TOWN)));
    set(journey.world(), tree, 0, 1);
    journey.leave(WOOD);
    let file = save(&mut journey, Some(HOUSE));
    journey.levels.edit(WOOD, |world| {
        let tree = authored(world, 1);
        set(world, tree, 1, 9);
    });

    let again = loaded(&journey, &file, Some(HOUSE));

    let tree = live(&again, known_in(WOOD, 1));
    let world = &again.engine.world;
    let key = world.components().key_named("Tank").expect("declared");
    let row = world.row(tree, key).expect("it has a tank");
    let held = [0, 1].map(|field| row.field(field));
    assert_eq!(held, [1, 9].map(|n| Some(ScriptValue::Int(n))));
}

/// **An imprint taken to another place follows its stamp and its level there**, its members with
/// it, and keeps what the player did to one of them.
#[test]
fn an_imprint_taken_elsewhere_follows_its_stamp_and_its_level() {
    for is_fort_left in [false, true] {
        let context = format!("the fort left: {is_fort_left}");
        let mut journey = Journey::with_woods(&[TOWN]);
        let in_the_level = journey.author_a_turret(FORT);
        for path in [FORT, TOWN] {
            journey.arrive(path);
        }
        let root = PersistentId::within(zone_of_level(FORT).as_id(), in_the_level);
        let form = &journey.project.turret;
        let parts = [form.barrel, form.sight];
        let known = parts.map(|part| PersistentId::within(root, part));
        let turret = live(&journey, root);
        carry(&mut journey, turret, Some(zone_of_level(TOWN)));
        rename(journey.world(), known[0], "Mine");
        if is_fort_left {
            journey.leave(FORT);
        }
        let file = save(&mut journey, None);
        let with = (journey.stamps(TURRET), SerializationGoal::EditorInterchange);
        edit_with(&journey.levels, FORT, with, |world| {
            let turret = world.entity_with_id(in_the_level).expect("laid");
            assert!(world.set_component(turret, placed(70.0)));
        });
        let newer = edited(&journey.project.turret.record, |world| {
            rename(world, parts[1], "Mk2");
        });
        journey.project.write(TURRET, &stamp_bytes(&newer));

        let (again, report) = reloaded(&journey, &file, None);

        let [barrel, sight] = known.map(|part| name_of(&again, part));
        assert_eq!((barrel.as_str(), sight.as_str()), ("Mine", "Mk2"));
        assert_eq!(report.entries, [], "{context}");
        let turret = live(&again, root);
        assert_eq!(again.x(turret), 70.0, "{context}");
        let world = &again.engine.world;
        let stamp = asset(TURRET);
        assert_eq!(world.get::<Imprint>(turret), Some(&Imprint { stamp }));
        for part in known.map(|part| live(&again, part)) {
            let member = world.get::<Member>(part).expect("a member still");
            assert_eq!(member.root, turret, "{context}");
            assert_eq!(world.zone_of(part), Some(zone_of_level(TOWN)));
        }
        assert_eq!(world.entity_count(), 6, "{context}: the town's and it");
    }
}
