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

//! A level, a stamp or a script edited while the game is elsewhere: the edit is there when
//! it comes back, with what the player did.

use khora_core::ecs::PersistentId;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    ComponentKey, ComponentProvenance, FieldKind, Name, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, World,
};

use super::rig::{placed, put, zone_of_level, Journey};
use crate::stamped_project::{edited, rename, stamp_bytes, TURRET};

const WOOD: &str = "levels/wood.kscene";
const FORT: &str = "levels/fort.kscene";

/// **What an author changes in a level the game is in is not the player's doing**: it is
/// there after a close and a reopening, beside what the player did.
#[test]
fn a_level_edited_while_open_is_not_the_players_doing() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    let tree = journey.the("Tree 1");
    journey.walk(tree, 10.0);
    journey.levels.edit(WOOD, |world| {
        for n in [1, 2] {
            let tree = world.entity_with_id(PersistentId::authored(n));
            assert!(world.set_component(tree.expect("a tree"), placed(200.0)));
        }
        put(world, 4, "Well", 4.0);
    });
    journey.leave(WOOD);

    journey.arrive(WOOD);

    let places = ["Tree 1", "Tree 2", "Tree 3", "Well"].map(|name| journey.x(journey.the(name)));
    assert_eq!(places, [10.0, 200.0, 3.0, 4.0]);
}

/// A fort of one turret, its barrel renamed by the player, left; and what the turret's root
/// is known by.
fn left_the_fort(sheets_wait: bool, beside: bool) -> (Journey, PersistentId) {
    let mut journey = Journey::new();
    journey.sheets_wait = sheets_wait;
    let root = journey.author_a_turret(FORT);
    if beside {
        journey.engine.lay(TURRET);
    }
    journey.arrive(FORT);
    let root = PersistentId::within(zone_of_level(FORT).as_id(), root);
    let barrel = PersistentId::within(root, journey.project.turret.barrel);
    rename(journey.world(), barrel, "Mine");
    journey.leave(FORT);
    (journey, root)
}

/// Edits the turret's file, its sight renamed, and lets the game hear of it.
fn edit_the_stamp(journey: &mut Journey) {
    let turret = &journey.project.turret;
    let newer = edited(&turret.record, |world| rename(world, turret.sight, "Mk2"));
    journey.project.write(TURRET, &stamp_bytes(&newer));
    journey.engine.announce(TURRET);
    journey.settle();
}

/// Asserts the fort's turret is of the newer stamp, the player's barrel kept.
#[track_caller]
fn assert_newer_and_mine(journey: &Journey, root: PersistentId) {
    let turret = &journey.project.turret;
    let name = |part| journey.engine.name(PersistentId::within(root, part));
    assert_eq!(name(turret.sight).as_deref(), Some("Mk2"));
    assert_eq!(name(turret.barrel).as_deref(), Some("Mine"));
}

/// **A stamp the world followed meanwhile is followed by a zone held whole**: come back to,
/// it stands on the revision the world does.
#[test]
fn a_stamp_followed_between_a_close_and_the_reopening() {
    let (mut journey, root) = left_the_fort(true, true);
    edit_the_stamp(&mut journey);
    assert_eq!(journey.called("Mk2").len(), 1, "the one beside followed");

    journey.arrive(FORT);

    assert_newer_and_mine(&journey, root);
    assert_eq!(journey.called("Mk2").len(), 2);
}

/// **A stamp edited while nothing of it is there reaches a zone left**, once come back to.
#[test]
fn an_edited_stamp_reaches_a_zone_left() {
    for sheets_wait in [false, true] {
        let (mut journey, root) = left_the_fort(sheets_wait, false);
        edit_the_stamp(&mut journey);

        journey.arrive(FORT);

        assert_newer_and_mine(&journey, root);
    }
}

fn field(name: &str, kind: FieldKind, default: ScriptValue) -> PackedField {
    PackedField {
        name: name.to_owned(),
        kind,
        default,
    }
}

/// Declares `Health` in `world`, holding a number, `current`.
fn declare_health(world: &mut World) -> ComponentKey {
    let current = field("current", FieldKind::Int, ScriptValue::Int(100));
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: "Health".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(vec![current]).expect("a valid layout"),
    });
    declared.expect("`Health` registers")
}

/// Returns the field `name` of the `Health` of the entity called `Guard`.
fn health(journey: &Journey, name: &str) -> Option<ScriptValue> {
    let world = &journey.engine.world;
    let key = world.components().key_named("Health")?;
    let columns = &world.components().vtable(key)?.columns;
    let slot = columns.packed()?.slot_of(name)?;
    world.row(journey.the("Guard"), key)?.field(slot)
}

/// **A script edited between a close and the reopening** gives the zone its new fields, the
/// player's values in those that stayed.
#[test]
fn a_script_edited_between_a_close_and_the_reopening() {
    let mut journey = Journey::new();
    journey.sheets_wait = true;
    journey.levels.author(WOOD, |world| {
        let key = declare_health(world);
        let guard = put(world, 1, "Guard", 1.0);
        let health = ScriptValue::Struct(vec![("current".into(), ScriptValue::Int(80))]);
        let given = world.add_runtime_component(guard, key, &health);
        given.expect("attaches");
    });
    journey.arrive(WOOD);
    let guard = journey.the("Guard");
    assert_eq!(health(&journey, "current"), Some(ScriptValue::Int(80)));
    let world = journey.world();
    let key = world.components().key_named("Health").expect("declared");
    let mut hurt = world.row_mut(guard, key).expect("it has some");
    hurt.set_field(0, &ScriptValue::Int(35)).expect("a number");
    journey.leave(WOOD);
    let newer = PackedLayout::new(vec![
        field("armour", FieldKind::Int, ScriptValue::Int(5)),
        field("current", FieldKind::Float, ScriptValue::Float(1.0)),
    ]);
    let relaid = journey
        .world()
        .relayout(key, newer.expect("a valid layout"));
    relaid.expect("the script is edited");

    journey.arrive(WOOD);

    assert_eq!(health(&journey, "armour"), Some(ScriptValue::Int(5)));
    assert_eq!(health(&journey, "current"), Some(ScriptValue::Float(35.0)));
    let guard = journey.engine.world.get::<Name>(journey.the("Guard"));
    assert_eq!(guard.map(Name::as_str), Some("Guard"));
}
