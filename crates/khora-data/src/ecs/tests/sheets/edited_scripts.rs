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
//! A script edited since a sheet was laid stands: the photo's rows come back under what is
//! declared today, and what they lost by it is told.

use super::*;
use crate::ecs::{
    ComponentProvenance, LossCause, PackedLayout, RelayoutReport, RuntimeComponentDecl, ScriptRole,
};

/// How many entities of a [`crowd`] hold a `Note`, from the first.
const NOTED: i64 = 6;

/// Lays a sheet on a [`crowd`], edits a declaration with `edit`, plays on, and wipes.
///
/// Returns the reports that say a value was lost.
fn edited(edit: impl Fn(&mut World, &Cast)) -> (World, Cast, Vec<RelayoutReport>) {
    let (mut world, cast) = crowd();
    let then = Held::of(&world);
    let sheet = world.lay_sheet();
    edit(&mut world, &cast);
    stir_places(&mut world, &cast);
    let lost = losses(wipe(&mut world, sheet));

    // All but the edited components are as they were.
    let held = Held::of(&world);
    assert_eq!(held.entities, then.entities);
    assert_eq!(held.queried, then.queried);
    assert_eq!(Held::of(last_laid(&world).1), then, "the photo is unmoved");
    (world, cast, lost)
}

/// The reports of `wiped` that tell of a value lost.
fn losses(wiped: WipedSheet) -> Vec<RelayoutReport> {
    let reports = wiped.relaid.into_iter();
    reports.filter(|report| !report.lost_nothing()).collect()
}

/// Moves and destroys entities holding a `Note`, whatever its fields are.
fn stir_places(world: &mut World, cast: &Cast) {
    world.get_mut::<Position>(cast.entities[0]).expect("held").0 = 70;
    assert!(world.remove_component_by_key(cast.entities[1], cast.note));
    assert!(world.despawn(cast.entities[2]));
    world.spawn(Position(71));
}

/// What field `name` of `Note` reads on each entity that holds one.
#[track_caller]
fn notes(world: &World, cast: &Cast, name: &str) -> Vec<ScriptValue> {
    let mut holders = world.holders(cast.note);
    holders.sort_unstable_by_key(|entity| entity.index);
    assert_eq!(holders, cast.entities[..NOTED as usize], "who holds one");
    let values = holders.iter().map(|id| read(world, *id, cast.note, name));
    values.map(|value| value.expect("a field")).collect()
}

fn counts() -> Vec<ScriptValue> {
    (0..NOTED).map(ScriptValue::Int).collect()
}

fn texts() -> Vec<ScriptValue> {
    let texts = (0..NOTED).map(|n| ScriptValue::Str(format!("note {n}")));
    texts.collect()
}

#[test]
fn a_field_added_since_stays_with_its_default() {
    let (mut world, cast, lost) = edited(|world, cast| {
        world.relayout(cast.note, relaid_note()).expect("relaid");
        let extra = ScriptValue::Float(8.0);
        write(world, cast.entities[3], cast.note, "extra", extra).expect("a number");
    });
    assert_eq!(lost, [], "no value had to go");
    assert_eq!(notes(&world, &cast, "count"), counts());
    assert_eq!(notes(&world, &cast, "text"), texts());
    let extra = notes(&world, &cast, "extra");
    assert!(extra.iter().all(|value| *value == ScriptValue::Float(1.5)));

    let extra = ScriptValue::Float(2.5);
    write(
        &mut world,
        cast.entities[2],
        cast.note,
        "extra",
        extra.clone(),
    )
    .expect("a number");
    let read_back = read(&world, cast.entities[2], cast.note, "extra");
    assert_eq!(read_back, Some(extra));
}

#[test]
fn a_field_removed_since_stays_gone_and_its_values_are_told() {
    let (world, cast, lost) = edited(|world, cast| {
        let counted = vec![field("count", FieldKind::Int, ScriptValue::Int(0))];
        world.relayout(cast.note, layout(counted)).expect("relaid");
    });
    assert_eq!(notes(&world, &cast, "count"), counts());
    assert_eq!(slot(&world, cast.note, "text"), None);

    let [report] = lost.as_slice() else {
        panic!("one component lost values: {lost:?}")
    };
    assert_eq!(report.component, "Note");
    assert_eq!(report.dropped, ["text"]);
    let mut told: Vec<_> = report.lost_in("text", LossCause::FieldDropped).collect();
    told.sort_unstable_by_key(|loss| loss.entity.index);
    let told: Vec<_> = (told.into_iter())
        .map(|loss| (loss.entity, loss.was.clone()))
        .collect();
    // The one destroyed since lost its own too.
    let held = cast.entities.iter().copied().zip(texts());
    assert_eq!(told, held.collect::<Vec<_>>());
}

#[test]
fn a_field_retyped_since_keeps_what_its_new_type_holds() {
    let (world, cast, lost) = edited(|world, cast| {
        let retyped = vec![
            field("count", FieldKind::Float, ScriptValue::Float(0.0)),
            field("text", FieldKind::Int, ScriptValue::Int(-1)),
        ];
        world.relayout(cast.note, layout(retyped)).expect("relaid");
    });
    let widened = (0..NOTED).map(|n| ScriptValue::Float(n as f32));
    let widened: Vec<_> = widened.collect();
    assert_eq!(notes(&world, &cast, "count"), widened);
    let refused = vec![ScriptValue::Int(-1); NOTED as usize];
    assert_eq!(notes(&world, &cast, "text"), refused);

    let [report] = lost.as_slice() else {
        panic!("one component lost values: {lost:?}")
    };
    let texts = report.lost_in("text", LossCause::Retyped).count();
    assert_eq!((texts, report.lost.len()), (NOTED as usize, NOTED as usize));
}

/// Fields come and go: a component that lost them all marks its rows, and one that gained
/// its first has a value on each.
#[test]
fn a_component_that_became_a_marker_since_stays_one() {
    let (world, cast, _) = edited(|world, cast| {
        let unit = layout(Vec::new());
        world.relayout(cast.note, unit).expect("relaid");
        let valued = layout(note_fields());
        world.relayout(cast.mark, valued).expect("relaid");
    });
    let vtable = |key| world.components().vtable(key).expect("declared");
    assert!(vtable(cast.note).marker && !vtable(cast.mark).marker);
    let mut noted = world.holders(cast.note);
    noted.sort_unstable_by_key(|entity| entity.index);
    assert_eq!(noted, cast.entities[..NOTED as usize]);
    for entity in [cast.entities[1], cast.entities[5]] {
        let count = read(&world, entity, cast.mark, "count");
        assert_eq!(count, Some(ScriptValue::Int(0)), "{entity:?}");
    }
    assert_eq!(world.holders(cast.mark).len(), 2);
}

#[test]
fn a_component_moved_to_another_domain_since_stays_there() {
    let (mut world, cast, lost) = edited(|world, cast| {
        let moved = world.move_component_domain(cast.note, SemanticDomain::Physics);
        moved.expect("moved");
        let moved = world.move_component_domain(cast.mark, SemanticDomain::Spatial);
        moved.expect("moved");
    });
    assert_eq!(lost, []);
    let domain = world.components().domain_of(cast.note);
    assert_eq!(domain, Some(SemanticDomain::Physics));
    assert_eq!(notes(&world, &cast, "count"), counts());
    assert_eq!(notes(&world, &cast, "text"), texts());
    let mut marked = world.holders(cast.mark);
    marked.sort_unstable_by_key(|entity| entity.index);
    assert_eq!(marked, [cast.entities[1], cast.entities[5]]);

    // Its rows are whole where they are: they can be written, moved and compacted.
    let count = ScriptValue::Int(55);
    write(&mut world, cast.entities[5], cast.note, "count", count).expect("a count");
    assert!(world.remove_component_by_key(cast.entities[0], cast.note));
    compact(&mut world);
    assert_eq!(world.holders(cast.note).len(), 5);
    let read_back = read(&world, cast.entities[5], cast.note, "count");
    assert_eq!(read_back, Some(ScriptValue::Int(55)));
}

#[test]
fn who_writes_a_component_since_edited_stays_as_declared() {
    let role = || ScriptRole::Behavior {
        module: "ai/note.erg".to_owned(),
        order: 3,
    };
    let (world, cast, lost) = edited(|world, cast| {
        let given = world.set_provenance(cast.note, ComponentProvenance::Runtime, true);
        given.expect("declared");
        world.set_script_role(cast.note, Some(role()));
        world.set_declared_by(cast.note, Some("ai/note.erg".to_owned()));
    });
    assert_eq!(lost, []);
    let vtable = world.components().vtable(cast.note).expect("declared");
    assert_eq!(vtable.provenance, ComponentProvenance::Runtime);
    assert!(vtable.resumable);
    assert!(matches!(
        &vtable.script,
        Some(ScriptRole::Behavior { order: 3, .. })
    ));
    assert_eq!(vtable.declared_by.as_deref(), Some("ai/note.erg"));
    assert_eq!(notes(&world, &cast, "count"), counts());
}

/// A scene keeps finite numbers alone: a component become authored since refuses the
/// others its photo holds.
#[test]
fn a_component_become_authored_since_loses_what_a_scene_cannot_keep() {
    let (mut world, cast) = crowd();
    let fields = vec![field("heat", FieldKind::Float, ScriptValue::Float(0.5))];
    let heat = world.register_runtime_component(RuntimeComponentDecl {
        name: "Heat".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Runtime,
        resumable: false,
        layout: PackedLayout::new(fields).expect("a valid layout"),
    });
    let heat = heat.expect("it registers");
    let infinite =
        ScriptValue::Struct(vec![("heat".to_owned(), ScriptValue::Float(f32::INFINITY))]);
    let burning = cast.entities[6];
    let added = world.add_runtime_component(burning, heat, &infinite);
    added.expect("the engine keeps any number");
    let sheet = world.lay_sheet();
    let authored = world.set_provenance(heat, ComponentProvenance::Authored, false);
    authored.expect("declared");

    let lost = losses(wipe(&mut world, sheet));

    let value = read(&world, burning, heat, "heat");
    assert_eq!(value, Some(ScriptValue::Float(0.5)), "its default");
    let [report] = lost.as_slice() else {
        panic!("one component lost a value: {lost:?}")
    };
    assert_eq!(report.component, "Heat");
    let mut refused = report.lost_in("heat", LossCause::Refused);
    assert_eq!(refused.next().map(|loss| loss.entity), Some(burning));
}

#[test]
fn a_component_declared_since_stays_declared_and_no_one_holds_it() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let fields = vec![field("n", FieldKind::Int, ScriptValue::Int(3))];
    let late = declare(&mut world, "Late", SemanticDomain::Script, fields);
    let holder = cast.entities[2];
    let added = world.add_runtime_component(holder, late, &ScriptValue::Unit);
    added.expect("new");

    wipe(&mut world, sheet);

    assert_eq!(world.components().key_named("Late"), Some(late));
    assert_eq!(world.holders(late), []);
    assert!(world.row(holder, late).is_none());
    let added = world.add_runtime_component(holder, late, &ScriptValue::Unit);
    added.expect("it can be given again");
    assert_eq!(
        read(&world, holder, late, "n"),
        Some(ScriptValue::Int(3)),
        "with its default"
    );
}

/// The photo keeps what it held: a field removed by mistake and put back has its values.
#[test]
fn a_field_removed_then_declared_again_comes_back_with_its_values() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let counted = vec![field("count", FieldKind::Int, ScriptValue::Int(0))];
    world.relayout(cast.note, layout(counted)).expect("relaid");
    wipe(&mut world, sheet);
    let whole = layout(note_fields());
    world.relayout(cast.note, whole).expect("relaid");
    assert_ne!(notes(&world, &cast, "text"), texts(), "the premise");

    let lost = losses(wipe(&mut world, sheet));

    assert_eq!(lost, [], "declared as in the photo");
    assert_eq!(notes(&world, &cast, "text"), texts());
}
