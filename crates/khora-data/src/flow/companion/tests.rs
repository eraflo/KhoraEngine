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

use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_core::script::{
    FrozenFrame, FrozenMachine, FrozenValue, InstanceLifecycle, PendingBody, PendingSequence,
    RecordedFault, ScriptSnapshot, ScriptValue, TimerRemaining,
};

use super::{companion_row, companion_snapshot};
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, Transform, World,
};

/// The companion's fields, in order — the same for every behavior.
const COMPANION: [&str; 10] = [
    "state",
    "state_fields",
    "timers",
    "pending",
    "spawned",
    "fault",
    "resume_failed",
    "owed",
    "update_owed",
    "fixed_owed",
];

fn entity(index: u32, generation: u32) -> EntityId {
    EntityId { index, generation }
}

/// A guard part-way through everything a companion records.
///
/// In `Alert` with its data, two countdowns (one spent), an attack winding up
/// whose machine holds an entity, spawned, a fault, a body owed its
/// `OnResumeFailed`.
fn busy() -> ScriptSnapshot {
    ScriptSnapshot {
        fields: Vec::new(),
        state: Some("Alert".to_owned()),
        state_fields: vec![
            ("level".to_owned(), ScriptValue::Int(5)),
            ("since".to_owned(), ScriptValue::Float(0.25)),
            (
                "home".to_owned(),
                ScriptValue::Vec3(Vec3::new(1.0, 2.0, 3.0)),
            ),
        ],
        timers: vec![
            TimerRemaining {
                repeating: true,
                interval: 0.25,
                state: None,
                ordinal: 0,
                remaining: Some(0.1),
            },
            TimerRemaining {
                repeating: false,
                interval: 2.0,
                state: Some("Alert".to_owned()),
                ordinal: 0,
                remaining: None,
            },
        ],
        pending: Some(PendingSequence {
            fingerprint: 0xFEDC_BA98_7654_3210,
            remaining: 0.75,
            running: 0.0,
            machine: FrozenMachine {
                body: PendingBody::Sequence,
                registers: vec![
                    FrozenValue::Int(1),
                    FrozenValue::Entity(entity(7, 3)),
                    FrozenValue::Text("winding".to_owned()),
                ],
                frames: vec![FrozenFrame {
                    function: "Guard::Attack".to_owned(),
                    base: 0,
                    return_pc: 0,
                    result: 0,
                    site: "expr.7d793037:await".to_owned(),
                    fingerprint: 0x0123_4567_89AB_CDEF,
                    locals: Vec::new(),
                    temporaries: Vec::new(),
                }],
                program_counter: 4,
                arguments: vec![FrozenValue::Int(7)],
            },
        }),
        lifecycle: InstanceLifecycle {
            owed: 0.0,
            update_owed: 0.0,
            fixed_owed: Vec::new(),
            spawned: true,
            fault: Some(RecordedFault {
                fingerprint: 0xDEAD_BEEF_0123_4567,
                reason: "a payload `Damaged` cannot take".to_owned(),
            }),
            resume_failed: vec!["Patrol.OnHit".to_owned()],
        },
    }
}

fn value_of<'r>(row: &'r [(String, ScriptValue)], name: &str) -> &'r ScriptValue {
    row.iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("the companion row has `{name}`: {row:?}"))
}

/// **A companion row is the companion's fields, in its layout's order** —
/// whatever the snapshot holds.
#[test]
fn a_companion_row_names_the_companion_fields_in_order() {
    for snapshot in [ScriptSnapshot::default(), busy()] {
        let row = companion_row(&snapshot).expect("a row");
        assert_eq!(
            row.iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            COMPANION
        );
    }
}

/// **The companion holds the state by name** — never a number — and `null`
/// for a behavior in no state.
#[test]
fn the_companion_holds_the_state_by_name() {
    let row = companion_row(&busy()).expect("a row");
    assert_eq!(
        value_of(&row, "state"),
        &ScriptValue::Str("Alert".to_owned())
    );

    let row = companion_row(&ScriptSnapshot::default()).expect("a row");
    assert_eq!(value_of(&row, "state"), &ScriptValue::Null);
    assert_eq!(
        value_of(&row, "pending"),
        &ScriptValue::Null,
        "nothing waits"
    );
    assert_eq!(value_of(&row, "fault"), &ScriptValue::Null, "no fault");
}

/// **The lifecycle's flag is the companion's `bool`**: whether `OnSpawn`
/// ran.
#[test]
fn the_lifecycle_flag_is_the_companion_bool() {
    let row = companion_row(&busy()).expect("a row");
    assert_eq!(value_of(&row, "spawned"), &ScriptValue::Bool(true));

    let row = companion_row(&ScriptSnapshot::default()).expect("a row");
    assert_eq!(value_of(&row, "spawned"), &ScriptValue::Bool(false));
}

/// **A companion row round trips a snapshot**: state and its data, the
/// countdowns, the suspended sequence, the fault and the owed bodies.
#[test]
fn a_companion_row_round_trips_a_snapshot() {
    for snapshot in [busy(), ScriptSnapshot::default()] {
        let row = companion_row(&snapshot).expect("a row");
        let back = companion_snapshot(&row).expect("reads back");
        assert_eq!(back, snapshot);
    }
}

/// **The behavior's own fields are not the companion's.**
///
/// They are its component's, so a snapshot's fields neither reach the row nor
/// come back from it.
#[test]
fn a_companion_row_keeps_none_of_the_behavior_fields() {
    let snapshot = busy().with_field("hp", ScriptValue::Int(40));

    let row = companion_row(&snapshot).expect("a row");
    assert!(
        row.iter()
            .all(|(name, _)| COMPANION.contains(&name.as_str())),
        "{row:?}"
    );
    let back = companion_snapshot(&row).expect("reads back");
    assert!(back.fields.is_empty(), "{:?}", back.fields);
    assert_eq!(back.state, snapshot.state);
    assert_eq!(back.pending, snapshot.pending);
}

/// **The entity a suspended machine holds is an `Entity` value of the row**,
/// so a save remaps it like any reference a declared component holds.
#[test]
fn an_entity_in_a_pending_sequence_is_an_entity_value_of_the_row() {
    fn holds(value: &ScriptValue, wanted: EntityId) -> bool {
        match value {
            ScriptValue::Entity(id) => *id == wanted,
            ScriptValue::Array(items) => items.iter().any(|item| holds(item, wanted)),
            ScriptValue::Struct(fields) => fields.iter().any(|(_, item)| holds(item, wanted)),
            _ => false,
        }
    }
    let row = companion_row(&busy()).expect("a row");
    assert!(
        holds(value_of(&row, "pending"), entity(7, 3)),
        "{:?}",
        value_of(&row, "pending")
    );
}

/// **An asset a suspended machine or the state's data holds is an `Asset`
/// value of the row**, with its kind and form, so the named set names it and
/// a save tells a made one apart; the row reads back to the same snapshot.
#[test]
fn an_asset_in_a_companion_is_an_asset_value_of_the_row() {
    use khora_core::asset::{kinds, AssetUUID, NamedAsset, ReferenceForm};
    use khora_core::script::ScriptAsset;
    fn holds(value: &ScriptValue, wanted: ScriptAsset) -> bool {
        match value {
            ScriptValue::Asset(asset) => *asset == wanted,
            ScriptValue::Array(items) => items.iter().any(|item| holds(item, wanted)),
            ScriptValue::Struct(fields) => fields.iter().any(|(_, item)| holds(item, wanted)),
            _ => false,
        }
    }
    let shot = ScriptAsset::new(NamedAsset::asset(
        AssetUUID::new_v5("sounds/shot.ogg"),
        kinds::SOUND,
    ));
    let hull = ScriptAsset::new(NamedAsset {
        uuid: AssetUUID::new(),
        kind: kinds::MESH,
        form: ReferenceForm::Made,
    });
    let mut snapshot = busy();
    snapshot
        .state_fields
        .push(("hull".to_owned(), ScriptValue::Asset(hull)));
    if let Some(pending) = snapshot.pending.as_mut() {
        pending.machine.registers.push(FrozenValue::Asset(shot));
        pending.machine.registers.push(FrozenValue::Asset(hull));
    }

    let row = companion_row(&snapshot).expect("a row");

    for (field, asset) in [("pending", shot), ("pending", hull), ("state_fields", hull)] {
        assert!(
            holds(value_of(&row, field), asset),
            "`{field}` holds no {asset:?}: {:?}",
            value_of(&row, field)
        );
    }
    assert_eq!(companion_snapshot(&row).expect("reads back"), snapshot);
}

/// **A row a companion cannot hold is refused**, never read as an empty
/// state: a `pending` that is no suspended sequence.
#[test]
fn a_companion_row_of_another_shape_is_refused() {
    let mut row = companion_row(&busy()).expect("a row");
    for (name, value) in &mut row {
        if name == "pending" {
            *value = ScriptValue::Int(3);
        }
    }
    assert!(companion_snapshot(&row).is_err());
}

/// **A companion row is a row the companion's columns hold**: attached to an
/// entity and read back from the `World`, it records the same snapshot.
#[test]
fn a_companion_row_is_stored_and_read_back_by_the_world() {
    let field = |name: &str, kind: FieldKind, default: ScriptValue| PackedField {
        name: name.to_owned(),
        kind,
        default,
    };
    let mut world = World::new();
    let key = world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Guard#state".to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Runtime,
            resumable: true,
            layout: PackedLayout::new(vec![
                field("state", FieldKind::Value, ScriptValue::Null),
                field(
                    "state_fields",
                    FieldKind::Value,
                    ScriptValue::Struct(Vec::new()),
                ),
                field("timers", FieldKind::Value, ScriptValue::Array(Vec::new())),
                field("pending", FieldKind::Value, ScriptValue::Null),
                field("spawned", FieldKind::Bool, ScriptValue::Bool(false)),
                field("fault", FieldKind::Value, ScriptValue::Null),
                field(
                    "resume_failed",
                    FieldKind::Value,
                    ScriptValue::Array(Vec::new()),
                ),
                field("owed", FieldKind::Float, ScriptValue::Float(0.0)),
                field("update_owed", FieldKind::Float, ScriptValue::Float(0.0)),
                field(
                    "fixed_owed",
                    FieldKind::Value,
                    ScriptValue::Array(Vec::new()),
                ),
            ])
            .expect("a valid layout"),
        })
        .expect("the companion registers");
    let guard = world.spawn(Transform::identity());
    let row = companion_row(&busy()).expect("a row");
    world
        .add_runtime_component(guard, key, &ScriptValue::Struct(row.clone()))
        .expect("the companion holds its row");

    let stored = world
        .row(guard, key)
        .expect("the guard holds its companion");
    let read: Vec<(String, ScriptValue)> = COMPANION
        .iter()
        .enumerate()
        .map(|(slot, name)| {
            (
                (*name).to_owned(),
                stored.field(slot).expect("every field reads"),
            )
        })
        .collect();
    assert_eq!(read, row);
    assert_eq!(companion_snapshot(&read).expect("reads back"), busy());
}

/// **A field the companion does not declare is ignored**: the row reads back
/// to the same snapshot, whatever the field holds.
#[test]
fn a_field_the_companion_does_not_declare_is_ignored() {
    let row = companion_row(&busy()).expect("a row");
    for value in [ScriptValue::Bool(true), ScriptValue::Null] {
        let mut with_more = row.clone();
        with_more.insert(4, ("initialised".to_owned(), value.clone()));
        assert_eq!(
            companion_snapshot(&with_more).expect("reads back"),
            busy(),
            "`initialised: {value:?}`"
        );
    }
}

/// **A companion missing an owed time is refused**, naming it, and so is one
/// whose owed time is of another type — never read as owing nothing.
#[test]
fn a_companion_missing_an_owed_time_is_refused() {
    let row = companion_row(&busy()).expect("a row");
    let refusal = |row: &[(String, ScriptValue)], name: &str, what: &str| {
        let refused = match companion_snapshot(row) {
            Ok(read) => panic!("`{name}` {what}: read as {:?}", read.lifecycle),
            Err(refused) => refused.to_string(),
        };
        assert!(
            refused.contains(&format!("`{name}`")),
            "`{name}` {what}: refused, but not for it: {refused}"
        );
    };

    let step = ScriptValue::Float(0.5);
    for (name, others) in [
        (
            "owed",
            [
                ScriptValue::Null,
                ScriptValue::Int(1),
                ScriptValue::Array(vec![step.clone()]),
            ],
        ),
        (
            "update_owed",
            [
                ScriptValue::Null,
                ScriptValue::Int(1),
                ScriptValue::Array(vec![step.clone()]),
            ],
        ),
        ("fixed_owed", [ScriptValue::Null, ScriptValue::Int(3), step]),
    ] {
        let mut missing = row.clone();
        missing.retain(|(field, _)| field != name);
        refusal(&missing, name, "missing");

        for other in others {
            let mut of_another_type = row.clone();
            for (field, value) in &mut of_another_type {
                if field == name {
                    *value = other.clone();
                }
            }
            refusal(&of_another_type, name, &format!("as {other:?}"));
        }
    }
}

/// **A fixed step owed that is no number is refused**: a list of steps holds
/// `float`s only.
#[test]
fn a_fixed_step_owed_of_another_type_is_refused() {
    let mut row = companion_row(&busy()).expect("a row");
    for (name, value) in &mut row {
        if name == "fixed_owed" {
            *value = ScriptValue::Array(vec![ScriptValue::Float(0.5), ScriptValue::Int(2)]);
        }
    }
    let read = companion_snapshot(&row);
    assert!(
        read.as_ref()
            .is_err_and(|refused| refused.to_string().contains("`fixed_owed`")),
        "{read:?}"
    );
}

/// **The fixed steps an instance is owed round trip through its companion.**
///
/// Each its own step, oldest first, as a `float[]`: a game saved owing two
/// steps of 1/120 s and one of 1/30 s loads owing exactly those. An entry that
/// is no step — zero, negative, not a number — is left out.
#[test]
fn a_companion_row_round_trips_the_fixed_steps_owed() {
    let owed = vec![1.0 / 120.0, 1.0 / 120.0, 1.0 / 30.0];
    let mut snapshot = busy();
    snapshot.lifecycle.fixed_owed = owed.clone();

    let row = companion_row(&snapshot).expect("a row");
    assert_eq!(
        value_of(&row, "fixed_owed"),
        &ScriptValue::Array(owed.iter().map(|step| ScriptValue::Float(*step)).collect())
    );
    let back = companion_snapshot(&row).expect("reads back");
    assert_eq!(back.lifecycle.fixed_owed, owed, "the three steps, in order");

    let entries = ScriptValue::Array(vec![
        ScriptValue::Float(0.0),
        ScriptValue::Float(-0.5),
        ScriptValue::Float(f32::NAN),
        ScriptValue::Float(1.0 / 60.0),
    ]);
    let invalid: Vec<(String, ScriptValue)> = row
        .into_iter()
        .map(|(name, held)| match name.as_str() {
            "fixed_owed" => (name, entries.clone()),
            _ => (name, held),
        })
        .collect();
    let back = companion_snapshot(&invalid).expect("reads back");
    assert_eq!(
        back.lifecycle.fixed_owed,
        vec![1.0 / 60.0],
        "only the one valid step is owed"
    );
}

/// **The time an instance's `Update` is still owed round trips through its
/// companion.**
///
/// As a `float`: a game saved while a turn had counted its countdowns but
/// stopped before its `Update` loads owing that `Update` the same seconds.
#[test]
fn a_companion_row_round_trips_the_time_update_is_owed() {
    let mut snapshot = busy();
    snapshot.lifecycle.update_owed = 0.375;

    let row = companion_row(&snapshot).expect("a row");
    assert_eq!(value_of(&row, "update_owed"), &ScriptValue::Float(0.375));
    let back = companion_snapshot(&row).expect("reads back");
    assert_eq!(
        back.lifecycle.update_owed, 0.375,
        "the seconds `Update` is owed"
    );
}
