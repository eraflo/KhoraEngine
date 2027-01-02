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

//! The schema trace of values at its edges, and the frozen machines a save holds.

#![allow(dead_code)]

use std::collections::BTreeMap;

use khora_core::asset::AssetUUID;
use khora_data::scene::record::{EntityRef, RecordError, ReferenceReader, ReferenceWriter};
use khora_data::scene::schema::schema_of;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use super::renames::SerializableStamina;
use super::*;

struct NoRefs;

impl ReferenceWriter for NoRefs {
    fn write_entity(&mut self, _entity: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

impl ReferenceReader for NoRefs {
    fn read_entity(&mut self, _reference: EntityRef) -> Result<EntityId, RecordError> {
        Err(RecordError("no entities here".into()))
    }
}

/// The canonical text of `T`'s schema.
fn text_of<T: DeserializeOwned>() -> String {
    schema_of::<T>().to_string()
}

// --- A field after an asset reference -------------------------------------

mod asset_then_f32 {
    use super::*;
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    pub struct Probe {
        pub texture: AssetUUID,
        pub a: f32,
        pub b: f32,
    }
}

mod asset_then_f64 {
    use super::*;
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    pub struct Probe {
        pub texture: AssetUUID,
        pub c: f64,
    }
}

/// `AssetUUID` refuses any bytes but sixteen: the trace answers it so, and goes
/// on to the fields after it.
#[test]
fn a_field_after_an_asset_reference_is_in_the_schema() {
    let text = schema_of::<asset_then_f32::Probe>().to_string();
    assert!(
        text.contains("a:f32"),
        "the fields after the asset reference are not traced: `{text}`"
    );
    assert_ne!(
        text_of::<asset_then_f32::Probe>(),
        text_of::<asset_then_f64::Probe>(),
        "two f32 retyped as one f64 after an asset reference: same schema"
    );
}

/// A registered component with fields after an asset reference: `UiText`'s
/// `size` comes after its `font`.
#[test]
fn a_registered_ui_text_traces_its_fields() {
    let text = schema_of::<khora_data::ui::SerializableUiText>().to_string();
    assert!(
        text.contains("size:f32"),
        "UiText's fields after `font` are not in its schema: `{text}`"
    );
}

// --- Two types under one serde name ---------------------------------------

mod first_u32 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Inner {
        pub x: u32,
    }
}
mod first_u64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Inner {
        pub x: u64,
    }
}
mod second {
    use super::*;
    #[derive(Deserialize)]
    pub struct Inner {
        pub label: String,
    }
}
mod pair_before {
    use super::*;
    #[derive(Deserialize)]
    #[serde(rename = "Pair")]
    pub struct Pair {
        pub a: first_u32::Inner,
        pub b: second::Inner,
    }
}
mod pair_after {
    use super::*;
    #[derive(Deserialize)]
    #[serde(rename = "Pair")]
    pub struct Pair {
        pub a: first_u64::Inner,
        pub b: second::Inner,
    }
}

/// Two types named alike are two containers: a change to the first `Inner`
/// shows beside a second from another module.
#[test]
fn two_types_sharing_a_serde_name_are_both_traced() {
    assert_ne!(
        text_of::<pair_before::Pair>(),
        text_of::<pair_after::Pair>(),
        "`{}` vs `{}`",
        schema_of::<pair_before::Pair>(),
        schema_of::<pair_after::Pair>()
    );
}

// --- Recursion through a map's value ---------------------------------------

mod node_f32 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub children: BTreeMap<String, Node>,
        pub weight: f32,
    }
}
mod node_f64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub children: BTreeMap<String, Node>,
        pub weight: f64,
    }
}

/// A recursion through a map's value does not hide the fields after the map.
#[test]
fn a_type_recursing_through_a_map_value_traces_its_later_fields() {
    assert_ne!(
        text_of::<node_f32::Node>(),
        text_of::<node_f64::Node>(),
        "`{}`",
        schema_of::<node_f32::Node>()
    );
}

// --- Registered materials ---------------------------------------------------

/// `StandardMaterial` holds an optional texture second: the fields after it are
/// traced as well.
#[test]
fn the_standard_material_schema_holds_every_field() {
    use khora_core::asset::StandardMaterial;
    let text = schema_of::<StandardMaterial>().to_string();
    for field in ["metallic:f32", "roughness:f32", "double_sided:bool"] {
        assert!(text.contains(field), "`{field}` is not in `{text}`");
    }
}

// --- A slot shared by a field and an element inside another field --------

mod tuple_u8 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub next: Option<Box<Node>>,
        pub limits: (Option<u8>, u8),
    }
}
mod tuple_u64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub next: Option<Box<Node>>,
        pub limits: (Option<u64>, u8),
    }
}

/// A tuple's element is not taken for the field of the same index of the struct
/// holding it: `next`, which recurses, does not stand for `limits[0]`.
#[test]
fn a_tuple_element_is_not_answered_with_another_fields_none() {
    let text = schema_of::<tuple_u8::Node>().to_string();
    assert!(text.contains("option<u8>"), "`{text}`");
    assert_ne!(
        text_of::<tuple_u8::Node>(),
        text_of::<tuple_u64::Node>(),
        "`{text}`"
    );
}

// --- A value no placeholder satisfies -------------------------------------

/// A value read from a string that none of the tracer's placeholders
/// (`""`, `"a"`, `"0"`) is — a version, a URL, a parsed name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Version(String);

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.split('.').count() == 3 {
            Ok(Self(text))
        } else {
            Err(serde::de::Error::custom("not a version"))
        }
    }
}

mod version_f32 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub version: Version,
        pub scale: f32,
    }
}
mod version_f64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub version: Version,
        pub scale: f64,
    }
}

/// serde cannot read past a field that refuses every placeholder: the trace of
/// such a type is incomplete, and says so.
#[test]
fn an_incomplete_schema_says_so() {
    let schema = schema_of::<version_f32::Probe>();
    assert!(!schema.is_complete(), "`{schema}`");
    assert!(!schema_of::<version_f64::Probe>().is_complete());
}

// --- A recursion cut short keeps a partial format ------------------------

mod weighted_u8 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub parent: Option<(Box<Node>, u8)>,
        pub children: Vec<(Node, u8)>,
        pub named: BTreeMap<String, (Node, u8)>,
    }
}
mod weighted_u64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub parent: Option<(Box<Node>, u64)>,
        pub children: Vec<(Node, u64)>,
        pub named: BTreeMap<String, (Node, u64)>,
    }
}

/// Where a recursion is cut — an option answered `None`, a sequence or a map
/// answered empty — the format of what held it is still whole.
#[test]
fn a_cut_recursion_keeps_the_whole_format_of_what_holds_it() {
    let text = schema_of::<weighted_u8::Node>().to_string();
    assert!(text.contains("tuple(Node,u8)"), "`{text}`");
    assert_ne!(
        text_of::<weighted_u8::Node>(),
        text_of::<weighted_u64::Node>(),
        "`{text}`"
    );
}

// --- Frozen machines -------------------------------------------------------

fn machines() -> Vec<khora_core::script::FrozenMachine> {
    use khora_core::script::{FrozenFrame, FrozenMachine, FrozenValue, PendingBody};
    vec![
        FrozenMachine {
            body: PendingBody::Spawn,
            registers: vec![],
            frames: vec![],
            program_counter: 0,
            arguments: Vec::new(),
        },
        FrozenMachine {
            body: PendingBody::Sequence,
            registers: vec![
                FrozenValue::Int(-3),
                FrozenValue::Float(0.5),
                FrozenValue::Literal("é".into()),
            ],
            frames: vec![],
            program_counter: 9,
            arguments: Vec::new(),
        },
        FrozenMachine {
            body: PendingBody::Timer {
                timer: "Guard.__every(0.25)".to_owned(),
                rearm: FrozenValue::Float(0.25),
            },
            registers: vec![FrozenValue::Unit, FrozenValue::Expired, FrozenValue::Null],
            frames: vec![
                FrozenFrame {
                    function: "Guard::OnSpotted".into(),
                    base: 0,
                    return_pc: 0,
                    result: 0,
                    site: String::new(),
                    fingerprint: 0,
                    locals: Vec::new(),
                    temporaries: Vec::new(),
                },
                FrozenFrame {
                    function: "Guard::Attack".into(),
                    base: 1,
                    return_pc: 3,
                    result: 2,
                    site: String::new(),
                    fingerprint: 0,
                    locals: Vec::new(),
                    temporaries: Vec::new(),
                },
            ],
            program_counter: u64::MAX,
            arguments: Vec::new(),
        },
    ]
}

/// A frozen machine, held directly — no wrapper, no form to tell apart —
/// through a record and every self-describing carrier of one, and through
/// `serde_json` and `rmp` directly.
#[test]
fn a_frozen_machine_round_trips_everywhere() {
    use khora_core::script::FrozenMachine;
    use khora_data::scene::record::{from_record, to_record, Record};
    struct Nothing;
    impl ReferenceWriter for Nothing {
        fn write_entity(&mut self, _e: EntityId) -> EntityRef {
            EntityRef::Outside
        }
    }
    for machine in machines() {
        let record = to_record(&machine, &mut Nothing).expect("record");
        assert_eq!(
            from_record::<FrozenMachine>(&record, &mut NoRefs).as_ref(),
            Ok(&machine)
        );
        let json: Record = serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
        assert_eq!(
            from_record::<FrozenMachine>(&json, &mut NoRefs).as_ref(),
            Ok(&machine),
            "json record"
        );
        let mp: Record = rmp_serde::from_slice(&rmp_serde::to_vec(&record).unwrap()).unwrap();
        assert_eq!(
            from_record::<FrozenMachine>(&mp, &mut NoRefs).as_ref(),
            Ok(&machine),
            "msgpack record"
        );
        let direct_json: FrozenMachine =
            serde_json::from_str(&serde_json::to_string(&machine).unwrap()).unwrap();
        assert_eq!(direct_json, machine, "direct json");
        let direct_mp: Result<FrozenMachine, _> =
            rmp_serde::from_slice(&rmp_serde::to_vec(&machine).unwrap());
        assert_eq!(direct_mp.ok().as_ref(), Some(&machine), "direct msgpack");
    }
}

/// A pending sequence holds its machine as a plain field: the sequence round
/// trips through a record with the machine it holds intact.
#[test]
fn a_pending_sequence_round_trips_with_its_frozen_machine() {
    use khora_core::script::PendingSequence;
    use khora_data::scene::record::{from_record, to_record};
    struct Nothing;
    impl ReferenceWriter for Nothing {
        fn write_entity(&mut self, _e: EntityId) -> EntityRef {
            EntityRef::Outside
        }
    }
    for machine in machines() {
        let sequence = PendingSequence {
            fingerprint: 0xDEAD_BEEF_0123_4567,
            remaining: 0.75,
            running: 0.0,
            machine,
        };
        let record = to_record(&sequence, &mut Nothing).expect("record");
        assert_eq!(
            from_record::<PendingSequence>(&record, &mut NoRefs).as_ref(),
            Ok(&sequence),
            "record"
        );
    }
}

mod alias_f32 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        #[serde(alias = "points")]
        pub reserve: f32,
        pub regen: f32,
    }
}
mod alias_f64 {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        #[serde(alias = "points")]
        pub reserve: f32,
        pub regen: f64,
    }
}

/// serde lists a field's aliases among the struct's fields, as
/// `#[component(formerly = …)]` on a field does to a renamed component
/// (`Stamina` here): the struct is traced with more names than it has fields.
#[test]
fn a_field_with_a_former_name_keeps_its_struct_in_the_schema() {
    assert_ne!(
        text_of::<alias_f32::Probe>(),
        text_of::<alias_f64::Probe>(),
        "`{}`",
        schema_of::<alias_f32::Probe>()
    );
    // serde lists aliased fields' names flat, so names and types cannot be
    // paired: what matters is that the struct is traced whole — not by its
    // name alone, not marked incomplete — with every name and every type.
    let stamina = schema_of::<SerializableStamina>().to_string();
    assert_ne!(stamina, "SerializableStamina", "traced by name alone");
    assert!(!stamina.contains("!incomplete"), "`{stamina}`");
    for name in ["reserve", "points", "regen"] {
        assert!(stamina.contains(name), "`{name}` is not in `{stamina}`");
    }
    assert_eq!(stamina.matches("f32").count(), 2, "`{stamina}`");
}

// --- A pending sequence holding every register kind, through a whole scene --

/// A behavior stopped in a schedule's body, its machine holding one register
/// of every kind — non-finite floats, empty and non-ASCII literals, an entity
/// — under a deep call stack.
fn every_register_snapshot(target: EntityId) -> khora_core::script::ScriptSnapshot {
    use khora_core::math::{LinearRgba, Quaternion, Vec2, Vec3, Vec4};
    use khora_core::script::{
        FrozenFrame, FrozenMachine, FrozenValue, PendingBody, PendingSequence, ScriptSnapshot,
    };
    let frames = (0..300u64)
        .map(|depth| FrozenFrame {
            function: format!("Guard::étape_{depth}_守"),
            base: depth,
            return_pc: depth * 3,
            result: depth,
            site: String::new(),
            fingerprint: 0,
            locals: Vec::new(),
            temporaries: Vec::new(),
        })
        .collect();
    ScriptSnapshot {
        pending: Some(PendingSequence {
            fingerprint: u64::MAX,
            remaining: f32::INFINITY,
            running: 0.0,
            machine: FrozenMachine {
                body: PendingBody::Timer {
                    timer: format!("Guard.__every(0.5)#{}", u32::MAX),
                    rearm: FrozenValue::Float(f32::NAN),
                },
                registers: vec![
                    FrozenValue::Unit,
                    FrozenValue::Int(i64::MIN),
                    FrozenValue::Int(i64::MAX),
                    FrozenValue::Float(f32::INFINITY),
                    FrozenValue::Float(f32::NEG_INFINITY),
                    FrozenValue::Float(f32::NAN),
                    FrozenValue::Float(-0.0),
                    FrozenValue::Bool(true),
                    FrozenValue::Entity(target),
                    FrozenValue::Literal(String::new()),
                    FrozenValue::Literal("héllo 世界 🎮\n\"\\".into()),
                    FrozenValue::Expired,
                    FrozenValue::Vec2(Vec2::new(f32::NAN, 1.0)),
                    FrozenValue::Vec3(Vec3::new(1.0, f32::INFINITY, -3.0)),
                    FrozenValue::Vec4(Vec4::new(1.0, 2.0, 3.0, f32::NEG_INFINITY)),
                    FrozenValue::Quat(Quaternion::new(0.0, 0.0, 0.0, 1.0)),
                    FrozenValue::Color(LinearRgba::new(0.1, 0.2, 0.3, f32::NAN)),
                    FrozenValue::Null,
                ],
                frames,
                program_counter: u64::MAX,
                arguments: Vec::new(),
            },
        }),
        lifecycle: khora_core::script::InstanceLifecycle {
            owed: 0.0,
            update_owed: 0.0,
            fixed_owed: Vec::new(),
            resume_failed: Vec::new(),
            spawned: true,
            fault: Some(khora_core::script::RecordedFault {
                fingerprint: u64::MAX,
                reason: "héllo 世界 🎮\n\"\\".into(),
            }),
        },
        ..ScriptSnapshot::default()
    }
}

/// `value` with each entity of `map` replaced, as text: the comparison a
/// NaN register still passes, `NaN` printing as itself.
fn remapped_debug(value: &impl std::fmt::Debug, map: &HashMap<EntityId, EntityId>) -> String {
    let mut text = format!("{value:?}");
    for (from, to) in map {
        text = text.replace(&format!("{from:?}"), &format!("{to:?}"));
    }
    text
}

/// A game save taken while a schedule's body is suspended keeps every
/// register — non-finite numbers included — every frame and what finishing
/// it owes, in the behavior's state companion, through every encoding. (A
/// scene holds no observed state at all.)
#[test]
fn a_pending_sequence_with_every_register_kind_survives_every_save_encoding() {
    use khora_core::script::ScriptValue;
    use khora_data::ecs::Transform;
    use khora_data::flow::companion::{companion_row, companion_snapshot};
    use khora_data::scene::{
        capture_save, compose, prepare_game, read_save_file, write_save_file, NoStamps,
    };

    use super::declared_components::{attach, declare_behavior, fields_of, state_of};
    let mut src = World::new();
    declare_behavior(&mut src, "Guard", "ai/guard.erg", Vec::new());
    let target = src.spawn(Transform::identity());
    let holder = src.spawn(Transform::identity());
    attach(&mut src, holder, "Guard", ScriptValue::Unit);
    for entity in [target, holder] {
        src.mark_authored(entity).expect("authored");
    }
    let base = capture_world(&src).expect("the base scene captures");
    let state = every_register_snapshot(target);
    let row = companion_row(&state).expect("a snapshot is a companion's fields");
    attach(
        &mut src,
        holder,
        &state_of("Guard"),
        ScriptValue::Struct(row),
    );

    let save = capture_save(&src, AssetUUID::new(), &base, &NoStamps).expect("the save captures");
    let mut failures = Vec::new();
    for (name, encoding) in every_encoding() {
        let file = match write_save_file(&save, encoding) {
            Ok(file) => file,
            Err(e) => {
                failures.push(format!("{name}: encode failed: {e}"));
                continue;
            }
        };
        let back = match read_save_file(&file) {
            Ok(back) => back,
            Err(e) => {
                failures.push(format!("{name}: decode of its own output failed: {e:?}"));
                continue;
            }
        };
        let mut dst = World::new();
        match compose(&base, &back, &NoStamps).and_then(|record| prepare_game(&mut dst, &record)) {
            Ok(prepared) => {
                prepared.commit(&mut dst, Identity::Keep);
            }
            Err(e) => {
                failures.push(format!("{name}: the load failed: {e}"));
                continue;
            }
        }
        let map = entity_map(&src, &dst);
        let loaded = fields_of(&dst, map[&holder], &state_of("Guard")).map(|row| {
            match companion_snapshot(&row) {
                Ok(snapshot) => format!("{snapshot:?}"),
                Err(e) => format!("not a snapshot: {e}"),
            }
        });
        let expected = remapped_debug(&state, &map);
        if loaded.as_deref() != Some(expected.as_str()) {
            failures.push(format!("{name}: loaded {loaded:?}"));
        }
    }

    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// A frozen machine is traced whole: every register kind, every body, every
/// frame field.
#[test]
fn a_frozen_machine_is_traced_whole() {
    let schema = schema_of::<khora_core::script::ScriptSnapshot>().to_string();
    assert!(!schema.contains("!incomplete"), "`{schema}`");
    for name in [
        "FrozenMachine",
        "program_counter",
        "registers",
        "frames",
        "return_pc",
        "result",
        "base",
        "function",
        "Timer",
        "rearm",
        "index",
        "Spawn",
        "Update",
        "Sequence",
        "Expired",
        "Text",
        "Literal",
        "Entity",
        "Quat",
        "Color",
        "Vec4",
        "Null",
    ] {
        assert!(schema.contains(name), "`{name}` is not in `{schema}`");
    }
}
