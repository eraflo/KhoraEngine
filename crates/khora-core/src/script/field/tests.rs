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

//! What a Rust field type is to a script: its Ergon spelling, the trip to a
//! `ScriptValue` and back, and the values a field refuses — and the hints
//! the inspector presents a script-declared field with.
//!
//! The spellings were once decided by parsing the `stringify!` form of a
//! field's type in the mirror generator; they are pinned here, through the
//! trait that replaced the parser, with the same facts.

use std::fmt::Debug;
use std::marker::PhantomData;

use super::{ErgonType, FieldHints, FieldRange, ScriptField};
use crate::asset::{kinds, AssetKind, AssetUUID, NamedAsset};
use crate::ecs::entity::EntityId;
use crate::math::{LinearRgba, Quaternion, Vec2, Vec3, Vec4};
use crate::script::{ScriptAsset, ScriptValue};

/// The Ergon spelling of `T`.
fn spelled<T: ScriptField>() -> String {
    T::ergon().to_string()
}

/// `value` sent to a script and read back.
fn round_trip<T: ScriptField + PartialEq + Debug>(value: T) {
    let script = value.to_script();
    let back = T::from_script(&script)
        .unwrap_or_else(|error| panic!("{value:?} came back refused: {error:?} (as {script:?})"));
    assert_eq!(
        back, value,
        "{value:?} did not survive the trip as {script:?}"
    );
}

// ─── Whether a type is a script field at all ────────────────────────────────

/// Says `false` for any type…
trait NotAScriptField {
    const IS: bool = false;
}
impl<T> NotAScriptField for T {}

/// …and `true`, through the inherent constant, for one that implements
/// `ScriptField`: the inherent item wins when its bound holds.
struct Probe<T>(PhantomData<T>);
impl<T: ScriptField> Probe<T> {
    const IS: bool = true;
}

// ─── Spellings ──────────────────────────────────────────────────────────────

#[test]
fn the_primitives_spell_as_ergon_writes_them() {
    assert_eq!(spelled::<f32>(), "float");
    assert_eq!(spelled::<bool>(), "bool");
    assert_eq!(spelled::<String>(), "string");
    assert_eq!(spelled::<EntityId>(), "Entity");
    assert_eq!(spelled::<Quaternion>(), "Quat");
    assert_eq!(spelled::<LinearRgba>(), "Color");
}

/// Ergon has one integer, 64-bit signed; every narrower width fits it.
#[test]
fn every_integer_that_fits_an_int_is_an_int() {
    for (rust, ergon) in [
        ("i8", i8::ergon()),
        ("i16", i16::ergon()),
        ("i32", i32::ergon()),
        ("i64", i64::ergon()),
        ("u8", u8::ergon()),
        ("u16", u16::ergon()),
        ("u32", u32::ergon()),
    ] {
        assert_eq!(ergon, ErgonType::Int, "{rust}");
        assert_eq!(ergon.to_string(), "int", "{rust}");
    }
}

/// `Vec3` is an engine type, not a `Vec` of `3`.
#[test]
fn the_vectors_are_engine_types_not_collections() {
    assert_eq!(Vec3::ergon(), ErgonType::Engine("Vec3"));
    assert_eq!(spelled::<Vec2>(), "Vec2");
    assert_eq!(spelled::<Vec3>(), "Vec3");
    assert_eq!(spelled::<Vec4>(), "Vec4");
}

/// The wrappers compose: an `Option` is `T?`, a `Vec` is `T[]`, nested as
/// written.
#[test]
fn optionals_and_arrays_spell_their_element() {
    assert_eq!(
        Vec::<EntityId>::ergon(),
        ErgonType::Array(Box::new(ErgonType::Entity))
    );
    assert_eq!(spelled::<Vec<EntityId>>(), "Entity[]");
    assert_eq!(
        Option::<i32>::ergon(),
        ErgonType::Optional(Box::new(ErgonType::Int))
    );
    assert_eq!(spelled::<Option<i32>>(), "int?");
    assert_eq!(spelled::<Vec<Vec<Vec3>>>(), "Vec3[][]");
    assert_eq!(spelled::<Option<Vec<i64>>>(), "int[]?");
    assert_eq!(spelled::<Vec<Option<f32>>>(), "float?[]");
}

/// **A number that would not survive the trip is refused** — by the type not
/// implementing the trait. Ergon's `int` is 64-bit signed and its `float`
/// 32-bit, so a `u64`, a `usize` or an `f64` read back could differ from what
/// was written; a field that lies is worse than one a script cannot see. A
/// wrapper over such a type is refused with it.
#[test]
fn a_width_that_would_truncate_is_not_a_script_field() {
    let refused = [
        ("u64", Probe::<u64>::IS),
        ("usize", Probe::<usize>::IS),
        ("f64", Probe::<f64>::IS),
        ("Option<u64>", Probe::<Option<u64>>::IS),
        ("Vec<f64>", Probe::<Vec<f64>>::IS),
        ("Vec<[u32; 2]>", Probe::<Vec<[u32; 2]>>::IS),
        ("Option<ScriptValue>", Probe::<Option<ScriptValue>>::IS),
    ];
    for (rust, is) in refused {
        assert!(!is, "`{rust}` must not be a script field");
    }

    // And the probe does tell the two apart.
    let accepted = [
        ("f32", Probe::<f32>::IS),
        ("Vec<Option<EntityId>>", Probe::<Vec<Option<EntityId>>>::IS),
    ];
    for (rust, is) in accepted {
        assert!(is, "`{rust}` is a script field");
    }
}

// ─── The trip ───────────────────────────────────────────────────────────────

#[test]
fn script_field_round_trips_every_supported_type() {
    round_trip(1.5f32);
    round_trip(-0.0f32);
    round_trip(f32::MAX);
    round_trip(i64::MIN);
    round_trip(i64::MAX);
    round_trip(i8::MIN);
    round_trip(i16::MAX);
    round_trip(i32::MIN);
    round_trip(u8::MAX);
    round_trip(u16::MAX);
    round_trip(u32::MAX);
    round_trip(true);
    round_trip(false);
    round_trip(String::from("Guard"));
    round_trip(String::new());
    round_trip(EntityId {
        index: 7,
        generation: 3,
    });
    round_trip(Vec2::new(1.0, -2.0));
    round_trip(Vec3::new(1.0, 2.0, 3.0));
    round_trip(Vec4::new(1.0, 2.0, 3.0, 4.0));
    round_trip(Quaternion::new(0.0, 1.0, 0.0, 0.0));
    round_trip(LinearRgba::new(0.25, 0.5, 0.75, 1.0));
    round_trip(Some(5i32));
    round_trip(None::<i32>);
    round_trip(vec![
        EntityId {
            index: 1,
            generation: 1,
        },
        EntityId {
            index: 2,
            generation: 4,
        },
    ]);
    round_trip(Vec::<Vec3>::new());
    round_trip(vec![Some(1.0f32), None]);
    round_trip(Some(vec![String::from("a"), String::from("b")]));
}

/// The script shapes are the ones the rest of the boundary speaks: an integer
/// of any width is an `Int`, the absent optional is `Null`, a list an `Array`.
#[test]
fn a_field_is_sent_in_the_shape_a_script_reads() {
    assert_eq!(7u8.to_script(), ScriptValue::Int(7));
    assert_eq!((-3i16).to_script(), ScriptValue::Int(-3));
    assert_eq!(2.5f32.to_script(), ScriptValue::Float(2.5));
    assert_eq!(
        String::from("hi").to_script(),
        ScriptValue::Str("hi".into())
    );
    assert_eq!(None::<f32>.to_script(), ScriptValue::Null);
    assert_eq!(Some(2.5f32).to_script(), ScriptValue::Float(2.5));
    assert_eq!(
        vec![1u32, 2].to_script(),
        ScriptValue::Array(vec![ScriptValue::Int(1), ScriptValue::Int(2)])
    );
    assert_eq!(
        Vec3::new(1.0, 2.0, 3.0).to_script(),
        ScriptValue::Vec3(Vec3::new(1.0, 2.0, 3.0))
    );
}

// ─── Refusals ───────────────────────────────────────────────────────────────

/// A NaN mass is not a mass, and an infinite speed is not a speed.
#[test]
fn a_non_finite_float_is_refused() {
    assert!(f32::from_script(&ScriptValue::Float(f32::NAN)).is_err());
    assert!(f32::from_script(&ScriptValue::Float(f32::INFINITY)).is_err());
    assert!(f32::from_script(&ScriptValue::Float(f32::NEG_INFINITY)).is_err());
    assert_eq!(f32::from_script(&ScriptValue::Float(1.5)), Ok(1.5));
    // Inside a wrapper too.
    assert!(Option::<f32>::from_script(&ScriptValue::Float(f32::NAN)).is_err());
    assert!(Vec::<f32>::from_script(&ScriptValue::Array(vec![
        ScriptValue::Float(1.0),
        ScriptValue::Float(f32::NAN),
    ]))
    .is_err());
}

/// An `int` is 64-bit; a narrower field takes only what it can hold, and
/// says so rather than wrapping.
#[test]
fn an_integer_out_of_range_is_refused() {
    assert!(u8::from_script(&ScriptValue::Int(300)).is_err());
    assert!(u8::from_script(&ScriptValue::Int(-1)).is_err());
    assert_eq!(u8::from_script(&ScriptValue::Int(255)), Ok(255));
    assert_eq!(u8::from_script(&ScriptValue::Int(0)), Ok(0));
    assert!(i8::from_script(&ScriptValue::Int(128)).is_err());
    assert_eq!(i8::from_script(&ScriptValue::Int(-128)), Ok(-128));
    assert!(u32::from_script(&ScriptValue::Int(i64::from(u32::MAX) + 1)).is_err());
    assert!(i32::from_script(&ScriptValue::Int(i64::from(i32::MIN) - 1)).is_err());
    assert!(u16::from_script(&ScriptValue::Int(-5)).is_err());
}

/// A value of another kind is refused, naming both: the field's type and the
/// value's.
#[test]
fn a_value_of_another_kind_is_refused_naming_both() {
    let error = f32::from_script(&ScriptValue::Bool(true)).expect_err("a bool is not a float");
    assert_eq!(error.expected, "float");
    assert_eq!(error.found, "bool");

    assert!(bool::from_script(&ScriptValue::Int(1)).is_err());
    assert!(String::from_script(&ScriptValue::Unit).is_err());
    assert!(Vec3::from_script(&ScriptValue::Vec2(Vec2::ZERO)).is_err());
    assert!(i64::from_script(&ScriptValue::Float(1.0)).is_err());
    assert!(Vec::<i64>::from_script(&ScriptValue::Int(1)).is_err());
    assert!(
        Vec::<i64>::from_script(&ScriptValue::Array(vec![ScriptValue::Str("x".into())])).is_err()
    );
    // `Null` is an optional's absence, never a value of a plain field.
    assert!(f32::from_script(&ScriptValue::Null).is_err());
    assert_eq!(Option::<f32>::from_script(&ScriptValue::Null), Ok(None));
}

/// Ergon's `float` accepts an `int` — `float m = 1;` holds an integer — so a
/// float field takes one as that float. The widening goes one way only: an
/// int field still refuses a float (above).
#[test]
fn a_float_field_takes_an_int_as_that_float() {
    assert_eq!(f32::from_script(&ScriptValue::Int(3)), Ok(3.0));
    assert_eq!(f32::from_script(&ScriptValue::Int(-2)), Ok(-2.0));
}

#[test]
fn a_type_reads_back_from_its_spelling() {
    for ty in [
        ErgonType::Bool,
        ErgonType::Int,
        ErgonType::Float,
        ErgonType::Str,
        ErgonType::Entity,
        ErgonType::Engine("Vec3"),
        ErgonType::named_struct("Loot"),
        ErgonType::Optional(Box::new(ErgonType::Engine("Quat"))),
        ErgonType::Array(Box::new(ErgonType::Optional(Box::new(ErgonType::Int)))),
    ] {
        assert_eq!(ErgonType::parse(&ty.to_string()), Some(ty));
    }
}

#[test]
fn a_type_is_saved_as_its_spelling() {
    let ty = ErgonType::Array(Box::new(ErgonType::Engine("Color")));
    let text = serde_json::to_string(&ty).expect("serializes");
    assert_eq!(text, "\"Color[]\"");
    assert_eq!(serde_json::from_str::<ErgonType>(&text).expect("reads"), ty);
    assert!(serde_json::from_str::<ErgonType>("\"int<\"").is_err());
}

#[test]
fn a_struct_signature_reads_back_with_its_fields() {
    let point = ErgonType::Struct {
        name: "Point".to_owned(),
        fields: Some(vec![
            ("x".to_owned(), ErgonType::Int),
            (
                "tags".to_owned(),
                ErgonType::Array(Box::new(ErgonType::Optional(Box::new(ErgonType::Str)))),
            ),
        ]),
    };
    let ty = ErgonType::Array(Box::new(ErgonType::Optional(Box::new(point))));
    assert_eq!(ty.signature(), "Point{x:int,tags:string?[]}?[]");
    assert_eq!(ty.to_string(), "Point?[]");
    assert_eq!(ErgonType::parse(&ty.signature()), Some(ty));
    assert_eq!(ErgonType::parse("Point{x:int"), None);
    assert_eq!(ErgonType::parse("Point{x}"), None);
}

#[test]
fn a_type_admits_only_its_own_values() {
    let note = ErgonType::Optional(Box::new(ErgonType::Int));
    assert!(note.admits(&ScriptValue::Null));
    assert!(note.admits(&ScriptValue::Int(3)));
    assert!(!note.admits(&ScriptValue::Str("sharp".to_owned())));

    let point = ErgonType::Struct {
        name: "Point".to_owned(),
        fields: Some(vec![("x".to_owned(), ErgonType::Str)]),
    };
    let x = |value: ScriptValue| ScriptValue::Struct(vec![("x".to_owned(), value)]);
    assert!(point.admits(&x(ScriptValue::Str("west".to_owned()))));
    assert!(
        !point.admits(&x(ScriptValue::Int(1))),
        "another shape of the struct"
    );
    assert!(
        ErgonType::Float.admits(&ScriptValue::Int(2)),
        "an int is taken as a float"
    );
    assert!(
        ErgonType::Engine("Vec3").admits(&ScriptValue::Vec3(crate::math::Vec3::new(0.0, 0.0, 0.0)))
    );
}

// ─── Units ──────────────────────────────────────────────────────────────────

/// **A duration and an angle are types of their own**, spelled as Ergon
/// writes them, and read back from that spelling — a file holding a field's
/// type keeps its unit — not as a struct of that name.
#[test]
fn a_duration_and_an_angle_read_back_from_their_spelling() {
    assert_eq!(ErgonType::Duration.to_string(), "Duration");
    assert_eq!(ErgonType::Angle.to_string(), "Angle");
    for ty in [
        ErgonType::Duration,
        ErgonType::Angle,
        ErgonType::Optional(Box::new(ErgonType::Duration)),
        ErgonType::Array(Box::new(ErgonType::Angle)),
    ] {
        assert_eq!(ErgonType::parse(&ty.to_string()), Some(ty.clone()));
        assert_eq!(ErgonType::parse(&ty.signature()), Some(ty));
    }
    assert_eq!(
        ErgonType::parse("Duration"),
        Some(ErgonType::Duration),
        "a duration is no struct named `Duration`"
    );
}

/// **A duration and an angle are saved as their spelling** and read back
/// from it.
#[test]
fn a_duration_and_an_angle_are_saved_as_their_spelling() {
    let ty = ErgonType::Optional(Box::new(ErgonType::Duration));
    let text = serde_json::to_string(&ty).expect("serializes");
    assert_eq!(text, "\"Duration?\"");
    assert_eq!(serde_json::from_str::<ErgonType>(&text).expect("reads"), ty);
}

/// **A duration and an angle hold a float** — the value they are stored as —
/// and nothing that is not a number.
#[test]
fn a_duration_and_an_angle_admit_a_float() {
    for ty in [ErgonType::Duration, ErgonType::Angle] {
        assert!(ty.admits(&ScriptValue::Float(2.5)), "{ty:?} holds a float");
        assert!(
            !ty.admits(&ScriptValue::Str("2s".to_owned())),
            "{ty:?} refuses text"
        );
        assert!(
            !ty.admits(&ScriptValue::Bool(true)),
            "{ty:?} refuses a bool"
        );
    }
    assert!(ErgonType::Optional(Box::new(ErgonType::Duration)).admits(&ScriptValue::Null));
}

/// **An `int` where a float is declared is widened at any depth** — inside
/// an optional, an array, a struct, a struct in a struct — and nothing else
/// changes: `null`, a field of no float type, a struct whose fields are not
/// known, a value of type `any`.
#[test]
fn an_int_is_widened_where_a_float_is_declared_at_any_depth() {
    let int = ScriptValue::Int;
    let float = ScriptValue::Float;
    let inner = ErgonType::Struct {
        name: "Fuse".to_owned(),
        fields: Some(vec![("wait".to_owned(), ErgonType::Duration)]),
    };
    let outer = ErgonType::Struct {
        name: "Bomb".to_owned(),
        fields: Some(vec![
            ("fuse".to_owned(), inner),
            ("count".to_owned(), ErgonType::Int),
        ]),
    };
    let bomb = |wait: ScriptValue| {
        ScriptValue::Struct(vec![
            (
                "fuse".to_owned(),
                ScriptValue::Struct(vec![("wait".to_owned(), wait)]),
            ),
            ("count".to_owned(), int(3)),
        ])
    };

    assert_eq!(ErgonType::Angle.widened(int(2)), float(2.0));
    assert_eq!(
        ErgonType::Optional(Box::new(ErgonType::Duration)).widened(int(2)),
        float(2.0)
    );
    assert_eq!(
        ErgonType::Optional(Box::new(ErgonType::Float)).widened(ScriptValue::Null),
        ScriptValue::Null
    );
    assert_eq!(
        ErgonType::Array(Box::new(ErgonType::Float))
            .widened(ScriptValue::Array(vec![int(1), float(0.5)])),
        ScriptValue::Array(vec![float(1.0), float(0.5)])
    );
    assert_eq!(outer.widened(bomb(int(4))), bomb(float(4.0)));
    assert_eq!(ErgonType::Int.widened(int(2)), int(2));
    assert_eq!(ErgonType::Any.widened(int(2)), int(2));
    assert_eq!(
        ErgonType::Struct {
            name: "Loose".to_owned(),
            fields: None,
        }
        .widened(ScriptValue::Struct(vec![("x".to_owned(), int(1))])),
        ScriptValue::Struct(vec![("x".to_owned(), int(1))])
    );
}

/// **A float names an `int` exactly only where no rounding happens**: up to
/// 2^24, and -2^63; never 2^24 + 1, nor `i64::MAX`, which rounds to 2^63.
#[test]
fn an_exact_float_is_found_only_for_an_int_a_float_names_exactly() {
    assert_eq!(ErgonType::exact_float(16_777_216), Some(16_777_216.0));
    assert_eq!(ErgonType::exact_float(-3), Some(-3.0));
    assert_eq!(ErgonType::exact_float(i64::MIN), Some(i64::MIN as f32));
    assert_eq!(ErgonType::exact_float(16_777_217), None);
    assert_eq!(ErgonType::exact_float(i64::MAX), None);
}

/// **Widening says whether every `int` it converted is exact**, at any
/// depth; an inexact one is still its nearest float.
#[test]
fn widening_tells_an_int_converted_inexactly_at_any_depth() {
    let int = ScriptValue::Int;
    let float = ScriptValue::Float;
    let inexact = 16_777_217;
    let optional = ErgonType::Optional(Box::new(ErgonType::Float));
    let array = ErgonType::Array(Box::new(ErgonType::Duration));
    let loot = ErgonType::Struct {
        name: "Loot".to_owned(),
        fields: Some(vec![("n".to_owned(), ErgonType::Angle)]),
    };

    assert_eq!(optional.widened_and_exact(int(3)), (float(3.0), true));
    assert_eq!(
        optional.widened_and_exact(int(inexact)),
        (float(inexact as f32), false)
    );
    assert_eq!(
        array.widened_and_exact(ScriptValue::Array(vec![int(1), int(inexact)])),
        (
            ScriptValue::Array(vec![float(1.0), float(inexact as f32)]),
            false
        )
    );
    assert_eq!(
        loot.widened_and_exact(ScriptValue::Struct(vec![("n".to_owned(), int(inexact))])),
        (
            ScriptValue::Struct(vec![("n".to_owned(), float(inexact as f32))]),
            false
        )
    );
    assert_eq!(
        ErgonType::Int.widened_and_exact(int(inexact)),
        (int(inexact), true),
        "an int field converts nothing"
    );
}

// ─── Asset references ───────────────────────────────────────────────────────

/// Each asset kind with the spelling Ergon writes its type with.
const ASSET_SPELLINGS: [(AssetKind, &str); 7] = [
    (kinds::PREFAB, "Prefab"),
    (kinds::SOUND, "Sound"),
    (kinds::MATERIAL, "Material"),
    (kinds::MESH, "Mesh"),
    (kinds::TEXTURE, "Texture"),
    (kinds::SCENE, "Scene"),
    (kinds::FONT, "Font"),
];

fn asset(kind: AssetKind) -> ErgonType {
    ErgonType::Asset(kind)
}

/// A script value naming the project asset `bytes` of `kind`.
fn asset_value(bytes: [u8; 16], kind: AssetKind) -> ScriptValue {
    ScriptValue::Asset(ScriptAsset::new(NamedAsset::asset(
        AssetUUID::from_bytes(bytes),
        kind,
    )))
}

/// **Each asset kind reads back from its spelling** as that kind — not as a
/// struct of that name, which the language would otherwise take it for.
#[test]
fn each_asset_kind_reads_back_from_its_spelling() {
    for (kind, spelling) in ASSET_SPELLINGS {
        assert_eq!(ErgonType::parse(spelling), Some(asset(kind)), "{spelling}");
        assert_ne!(
            ErgonType::parse(spelling),
            Some(ErgonType::named_struct(spelling)),
            "`{spelling}` is no struct"
        );
    }
}

/// **An optional asset, an array of assets and an array of optional assets
/// read back** from their spelling, as any other type's do.
#[test]
fn an_optional_and_an_array_of_assets_read_back_from_their_spelling() {
    assert_eq!(
        ErgonType::parse("Sound?"),
        Some(ErgonType::Optional(Box::new(asset(kinds::SOUND))))
    );
    assert_eq!(
        ErgonType::parse("Mesh[]"),
        Some(ErgonType::Array(Box::new(asset(kinds::MESH))))
    );
    assert_eq!(
        ErgonType::parse("Texture?[]"),
        Some(ErgonType::Array(Box::new(ErgonType::Optional(Box::new(
            asset(kinds::TEXTURE)
        )))))
    );
}

/// **An asset type is shown as Ergon spells it and saved by its kind name**,
/// with its `?` and `[]`, and both read back.
#[test]
fn an_asset_type_is_written_as_its_spelling() {
    for (kind, spelling) in ASSET_SPELLINGS {
        let ty = asset(kind);
        let saved = format!("asset<{}>", kind.name());
        assert_eq!(ty.to_string(), spelling);
        assert_eq!(ty.signature(), saved);
        let optional = ErgonType::Optional(Box::new(ty.clone()));
        assert_eq!(optional.to_string(), format!("{spelling}?"));
        assert_eq!(optional.signature(), format!("{saved}?"));
        let array = ErgonType::Array(Box::new(optional.clone()));
        assert_eq!(array.to_string(), format!("{spelling}?[]"));
        for written in [ty, optional, array] {
            assert_eq!(
                ErgonType::parse(&written.to_string()),
                Some(written.clone())
            );
            assert_eq!(
                ErgonType::parse(&written.signature()),
                Some(written.clone())
            );
        }
    }
}

/// **An asset type is saved as its signature** — what a declared field's
/// record keeps — and read back from it.
#[test]
fn an_asset_type_is_saved_as_its_spelling() {
    let ty = ErgonType::Optional(Box::new(asset(kinds::PREFAB)));
    let text = serde_json::to_string(&ty).expect("serializes");
    assert_eq!(text, "\"asset<prefab>?\"");
    assert_eq!(serde_json::from_str::<ErgonType>(&text).expect("reads"), ty);
}

/// **An asset type admits an asset reference of its kind** and nothing else:
/// no entity, no text, no struct, and no `null` unless the type is optional.
#[test]
fn an_asset_type_admits_an_asset_reference_and_nothing_else() {
    for (kind, _) in ASSET_SPELLINGS {
        let reference = asset_value([0x5c; 16], kind);
        let ty = asset(kind);
        assert!(ty.admits(&reference), "{kind:?} admits an asset reference");
        for other in [
            ScriptValue::Entity(EntityId {
                index: 1,
                generation: 0,
            }),
            ScriptValue::Str("bullet.kprefab".to_owned()),
            ScriptValue::Int(0),
            ScriptValue::Struct(Vec::new()),
            ScriptValue::Null,
        ] {
            assert!(!ty.admits(&other), "{kind:?} refuses {other:?}");
        }
        let optional = ErgonType::Optional(Box::new(ty));
        assert!(optional.admits(&ScriptValue::Null), "{kind:?}? admits null");
        assert!(optional.admits(&reference), "{kind:?}? admits a reference");
    }
    let mesh = asset_value([0x5c; 16], kinds::MESH);
    assert!(
        ErgonType::Array(Box::new(asset(kinds::MESH)))
            .admits(&ScriptValue::Array(vec![mesh.clone(), mesh])),
        "an array of meshes admits references"
    );
}

/// **An asset is no other type's value**: an `Entity` field, a struct field
/// and a `string` field refuse an asset reference.
#[test]
fn another_type_refuses_an_asset_reference() {
    let reference = asset_value([0x6d; 16], kinds::PREFAB);
    assert!(!ErgonType::Entity.admits(&reference));
    assert!(!ErgonType::Str.admits(&reference));
    assert!(!ErgonType::named_struct("Prefab").admits(&reference));
    assert!(!ErgonType::Engine("Vec3").admits(&reference));
}

/// The parsed shape of `spelling`, each asset type written `asset:<kind name>`.
fn kinds_parsed(spelling: &str) -> Option<String> {
    fn shape(ty: &ErgonType) -> String {
        match ty {
            ErgonType::Asset(kind) => format!("asset:{}", kind.name()),
            ErgonType::Optional(inner) => format!("{}?", shape(inner)),
            ErgonType::Array(inner) => format!("{}[]", shape(inner)),
            ErgonType::Struct {
                name,
                fields: Some(fields),
            } => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|(field, ty)| format!("{field}:{}", shape(ty)))
                    .collect();
                format!("{name}{{{}}}", fields.join(","))
            }
            other => other.to_string(),
        }
    }
    ErgonType::parse(spelling).map(|ty| shape(&ty))
}

/// **An Ergon asset type names the registered kind it spells**, inside an
/// optional, an array and a struct's field alike; a font is one.
#[test]
fn ergon_asset_types_name_registered_kinds() {
    for (spelling, parsed) in [
        ("Prefab?[]", "asset:prefab?[]"),
        ("Sound?", "asset:sound?"),
        ("Font?", "asset:font?"),
        ("Loot{a:Mesh?}", "Loot{a:asset:mesh?}"),
    ] {
        assert_eq!(
            kinds_parsed(spelling).as_deref(),
            Some(parsed),
            "{spelling}"
        );
    }
}

/// **An asset type is saved by its kind's registered name**, `asset<texture>`,
/// the key records already use, and reads back from it.
#[test]
fn an_asset_type_is_saved_by_its_kind_name() {
    let ty = asset(kinds::TEXTURE);
    assert_eq!(ty.signature(), "asset<texture>");
    assert_eq!(ErgonType::parse(&ty.signature()), Some(ty));
}

/// **A kind no script spells round-trips through its signature**: a shader
/// field reads back a shader, not a struct named `shader`.
#[test]
fn a_kind_without_an_ergon_name_round_trips() {
    for kind in [kinds::SHADER, kinds::SCRIPT] {
        let ty = asset(kind);
        assert_eq!(
            ErgonType::parse(&ty.signature()),
            Some(ty.clone()),
            "{kind}"
        );
        let array = ErgonType::Array(Box::new(ErgonType::Optional(Box::new(ty))));
        assert_eq!(
            ErgonType::parse(&array.signature()),
            Some(array.clone()),
            "{kind}"
        );
    }
}

/// **An unknown asset kind is not read as a struct**: `asset<nope>` is no
/// type, and its record refuses it by name, while a bare `Nope` stays the
/// language's own struct.
#[test]
fn an_unknown_asset_kind_is_not_read_as_a_struct() {
    assert_eq!(
        ErgonType::parse("asset<texture>"),
        Some(asset(kinds::TEXTURE)),
        "the saved form of a registered kind reads"
    );
    assert_eq!(ErgonType::parse("asset<nope>"), None);
    assert_eq!(ErgonType::parse("asset<nope>?"), None);
    assert_eq!(ErgonType::parse("Loot{a:asset<nope>}"), None);
    assert_eq!(
        ErgonType::parse("Nope"),
        Some(ErgonType::named_struct("Nope"))
    );
    let error = serde_json::from_str::<ErgonType>("\"asset<nope>\"")
        .expect_err("an unregistered kind is refused");
    assert!(
        error
            .to_string()
            .contains("asset kind `nope` is not registered"),
        "{error}"
    );
}

/// **A field refuses an asset of another kind**: a texture field takes a
/// texture, never a mesh, at any depth.
#[test]
fn a_field_refuses_an_asset_of_another_kind() {
    let mesh = asset_value([0x7e; 16], kinds::MESH);
    let texture = asset_value([0x7e; 16], kinds::TEXTURE);
    assert!(!asset(kinds::TEXTURE).admits(&mesh));
    assert!(asset(kinds::TEXTURE).admits(&texture));
    assert!(!ErgonType::Optional(Box::new(asset(kinds::TEXTURE))).admits(&mesh));
    assert!(!ErgonType::Array(Box::new(asset(kinds::TEXTURE)))
        .admits(&ScriptValue::Array(vec![texture, mesh.clone()])));
    assert!(
        ErgonType::Any.admits(&mesh),
        "an `any` slot takes every kind"
    );
}

// ─── Inspector hints ────────────────────────────────────────────────────────

fn range(min: f64, max: f64) -> FieldRange {
    FieldRange { min, max }
}

/// **A range holds both its bounds**: a value at `min`, at `max` or between
/// them is inside; one a hair below or above is not.
#[test]
fn a_range_contains_its_bounds_and_what_lies_between() {
    let hp = range(0.0, 100.0);
    for inside in [0.0, 0.5, 50.0, 100.0] {
        assert!(hp.contains(inside), "{inside} lies in 0..=100");
    }
    for outside in [-0.001, -50.0, 100.001, 150.0] {
        assert!(!hp.contains(outside), "{outside} lies outside 0..=100");
    }

    let arc = range(-1.5, 1.5);
    assert!(arc.contains(-1.5) && arc.contains(0.0) && arc.contains(1.5));
    assert!(!arc.contains(-1.6) && !arc.contains(1.6));
}

/// **Clamping brings a value to the nearest bound**, and leaves a value
/// already inside — a bound included — exactly as it was.
#[test]
fn clamping_brings_a_value_back_to_the_nearest_bound() {
    let hp = range(0.0, 100.0);
    assert_eq!(hp.clamp(-20.0), 0.0);
    assert_eq!(hp.clamp(150.0), 100.0);
    assert_eq!(hp.clamp(42.5), 42.5);
    assert_eq!(hp.clamp(0.0), 0.0);
    assert_eq!(hp.clamp(100.0), 100.0);

    let below_zero = range(-10.0, -2.0);
    assert_eq!(below_zero.clamp(0.0), -2.0);
    assert_eq!(below_zero.clamp(-30.0), -10.0);
    assert_eq!(below_zero.clamp(-4.0), -4.0);
}

/// **The fraction is where a value sits between the bounds**: `0` at the
/// minimum, `1` at the maximum, linear between — on a range that does not
/// start at zero too.
#[test]
fn the_fraction_is_where_a_value_sits_between_the_bounds() {
    let hp = range(0.0, 100.0);
    assert_eq!(hp.fraction(0.0), 0.0);
    assert_eq!(hp.fraction(100.0), 1.0);
    assert_eq!(hp.fraction(25.0), 0.25);

    let arc = range(-10.0, 10.0);
    assert_eq!(arc.fraction(-10.0), 0.0);
    assert_eq!(arc.fraction(0.0), 0.5);
    assert_eq!(arc.fraction(5.0), 0.75);
    assert_eq!(arc.fraction(10.0), 1.0);
}

/// **The fraction of a value outside the range is clamped** at both ends:
/// a gauge never draws past its track.
#[test]
fn the_fraction_of_a_value_outside_the_range_is_clamped_at_both_ends() {
    let hp = range(0.0, 100.0);
    assert_eq!(hp.fraction(-50.0), 0.0);
    assert_eq!(hp.fraction(150.0), 1.0);
    assert_eq!(hp.fraction(1e12), 1.0);

    let arc = range(-10.0, 10.0);
    assert_eq!(arc.fraction(-11.0), 0.0);
    assert_eq!(arc.fraction(11.0), 1.0);
}

/// **Hints are empty only when none is given**: the default is empty, and a
/// range, a tooltip or a header alone is not.
#[test]
fn hints_are_empty_only_when_no_hint_is_given() {
    assert!(FieldHints::default().is_empty());

    let given = [
        FieldHints {
            range: Some(range(0.0, 1.0)),
            ..FieldHints::default()
        },
        FieldHints {
            tooltip: Some("How hard it hits".to_owned()),
            ..FieldHints::default()
        },
        FieldHints {
            header: Some("Combat".to_owned()),
            ..FieldHints::default()
        },
        FieldHints {
            range: Some(range(-1.0, 1.0)),
            tooltip: Some("Lean".to_owned()),
            header: Some("Motion".to_owned()),
        },
    ];
    for hints in given {
        assert!(!hints.is_empty(), "{hints:?} gives a hint");
    }
}

/// **A float rounded a step past a bound is at it**: `3000ms` is `3.0000002`
/// seconds and lies within `0s..=3s`; a value clearly past a bound does not.
#[test]
fn a_float_rounded_past_a_bound_is_held_at_it() {
    let cooldown = range(0.0, 3.0);
    assert!(!cooldown.contains(f64::from(3000.0_f32 * 0.001)));
    assert!(cooldown.holds(f64::from(3000.0_f32 * 0.001)));
    assert!(range(0.7, 2.0).holds(f64::from(700.0_f32 * 0.001)));
    for outside in [3.001, -0.001, 4.0] {
        assert!(!cooldown.holds(outside), "{outside} lies past 0..=3");
    }
}

/// **Clamping never panics**, whatever bounds a damaged file gave: a
/// reversed or a not-a-number range still yields a value.
#[test]
fn clamping_by_damaged_bounds_does_not_panic() {
    let _ = range(10.0, 0.0).clamp(5.0);
    let _ = range(f64::NAN, 1.0).clamp(0.5);
    let _ = range(0.0, f64::NAN).clamp(0.5);
}
