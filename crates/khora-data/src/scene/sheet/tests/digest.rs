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

//! A value's digest: one value, one digest, whatever wrote it.

use super::fixtures::SheetEveryKind;
use super::*;
use crate::scene::record::{EntityRef, VariantPayload};
use crate::scene::save::scene_as_read;
use crate::scene::sheet::Digest;
use crate::scene::{CompactEncoding, MsgPackEncoding, SceneEncoding, TextEncoding};

/// A sheet names the value below by its digest, and the level comes back from
/// a file: the digest is the value's, not its encoding's.
#[test]
fn a_value_digests_alike_in_every_encoding() {
    let record = level(|world| {
        let friend = place(world, 1, SheetEveryKind::default());
        let kinds = SheetEveryKind {
            friend: Some(friend),
            ..SheetEveryKind::default()
        };
        place(world, 2, kinds);
    });
    let encodings: [&dyn SceneEncoding; 3] = [&TextEncoding, &CompactEncoding, &MsgPackEncoding];
    for encoding in encodings {
        let bytes = encoding.encode(&record).expect("encodes");
        let decoded = encoding.decode(&bytes).expect("decodes");
        let (read, _) = scene_as_read(&decoded, &[]).expect("reads");
        for n in [1, 2] {
            let written = components(&record, id(n))["SheetEveryKind"];
            let read = components(&read, id(n))["SheetEveryKind"];
            assert_eq!(Digest::of(read), Digest::of(written), "{}", encoding.id());
        }
    }
}

#[test]
fn a_float_digests_by_its_bits_whatever_its_width() {
    let single = |value| Digest::of(&Record::F32(value));
    let double = |value| Digest::of(&Record::F64(value));
    assert_ne!(single(-0.0), single(0.0));
    assert_eq!(single(f32::NAN), single(f32::NAN));
    assert_eq!(double(f64::NAN), double(f64::NAN));
    assert_eq!(single(0.1), double(f64::from(0.1_f32)));
    assert_ne!(single(0.1), double(0.1));
}

/// A width is how a number is stored, a type name how the code spells it:
/// neither is the value.
#[test]
fn a_digest_names_no_type() {
    assert_eq!(Digest::of(&Record::I64(7)), Digest::of(&Record::U64(7)));
    let named = |name: &str| {
        Digest::of(&Record::Struct {
            name: name.to_owned(),
            fields: vec![("a".to_owned(), Record::I64(1))],
        })
    };
    assert_eq!(named("Purse"), named("Wallet"));
}

#[test]
fn values_that_differ_digest_apart() {
    let text = |text: &str| Record::Str(text.to_owned());
    let of = |field: &str, value: Record| Record::Struct {
        name: "Purse".to_owned(),
        fields: vec![(field.to_owned(), value)],
    };
    let variant = |variant: &str, payload: VariantPayload| Record::Variant {
        enum_name: "Form".to_owned(),
        variant: variant.to_owned(),
        payload,
    };
    let values = [
        text(""),
        text("ab"),
        text("abc"),
        text("1"),
        Record::Bytes(b"ab".to_vec()),
        Record::Seq(vec![]),
        Record::Seq(vec![text("ab")]),
        Record::Seq(vec![text("a"), text("b")]),
        Record::Seq(vec![text("b"), text("a")]),
        Record::Seq(vec![Record::Seq(vec![text("a")]), text("b")]),
        Record::Seq(vec![Record::Seq(vec![text("a"), text("b")])]),
        Record::Seq(vec![Record::Seq(vec![]), Record::Seq(vec![])]),
        Record::Map(vec![]),
        Record::Map(vec![(text("a"), text("b"))]),
        Record::I64(1),
        Record::I64(-1),
        Record::U64(u64::MAX),
        Record::F64(1.0),
        Record::Bool(true),
        Record::Bool(false),
        Record::Char('1'),
        Record::Unit,
        Record::None,
        Record::Some(Box::new(Record::None)),
        Record::Some(Box::new(Record::I64(1))),
        of("coins", Record::I64(1)),
        of("money", Record::I64(1)),
        of("coins", Record::I64(2)),
        variant("Calm", VariantPayload::Unit),
        variant("Beast", VariantPayload::Unit),
        variant("Beast", VariantPayload::Newtype(Box::new(Record::I64(1)))),
        variant(
            "Beast",
            VariantPayload::Struct(vec![("claws".to_owned(), Record::I64(1))]),
        ),
        Record::Entity(EntityRef::Id(id(1))),
        Record::Entity(EntityRef::Id(id(2))),
        Record::Entity(EntityRef::Outside),
    ];
    for (index, a) in values.iter().enumerate() {
        for b in &values[index + 1..] {
            assert_ne!(Digest::of(a), Digest::of(b), "{a:?} and {b:?}");
        }
    }
}
