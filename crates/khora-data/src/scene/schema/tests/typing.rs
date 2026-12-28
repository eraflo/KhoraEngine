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

//! A value read back from each encoding, given the types its file left out.

use serde::Serialize;

use super::*;
use crate::scene::record::{to_record, EntityRef, Record, RecordError, ReferenceWriter};
use crate::scene::sheet::{LeafPath, LeafStep};

#[derive(Serialize, Deserialize)]
struct Inches(f32);

#[derive(Serialize, Deserialize)]
struct Pair(u8, i16);

#[derive(Serialize, Deserialize)]
struct Marker;

#[derive(Serialize, Deserialize)]
struct Blade {
    length: Inches,
    initial: char,
    notes: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Grip {
    Bare,
    Wrapped(Blade),
    Studded(u8, f32),
    Carved { depth: f64, marks: Vec<i32> },
}

#[derive(Serialize, Deserialize)]
struct Sword {
    blade: Blade,
    grips: Vec<Grip>,
    pair: Pair,
    marker: Marker,
    weights: BTreeMap<String, f32>,
    nothing: Option<f32>,
}

/// Writes no entity: a sword holds none.
struct NoEntity;

impl ReferenceWriter for NoEntity {
    fn write_entity(&mut self, _: khora_core::ecs::entity::EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

fn blade() -> Blade {
    Blade {
        length: Inches(0.1),
        initial: 'é',
        notes: Some("dull".to_owned()),
    }
}

fn sword() -> Record {
    let sword = Sword {
        blade: blade(),
        grips: vec![
            Grip::Bare,
            Grip::Wrapped(blade()),
            Grip::Studded(3, 2.1),
            Grip::Carved {
                depth: 0.7,
                marks: vec![-1, 2],
            },
        ],
        pair: Pair(1, -2),
        marker: Marker,
        weights: BTreeMap::from([("tip".to_owned(), 0.3)]),
        nothing: None,
    };
    let written: Result<Record, RecordError> = to_record(&sword, &mut NoEntity);
    written.expect("a sword is written")
}

fn typing() -> Typing {
    Typing::new(schema_of::<Sword>(), &[])
}

/// `record` as a text file, then as a compact one naming no struct, hands it back.
fn as_files_hold(record: &Record) -> [Record; 2] {
    let text = serde_json::to_string(record).expect("text writes it");
    let packed = rmp_serde::to_vec_named(record).expect("MessagePack writes it");
    [
        serde_json::from_str(&text).expect("text reads it"),
        rmp_serde::from_slice(&packed).expect("MessagePack reads it"),
    ]
}

fn at(path: &[&str]) -> LeafPath {
    let steps = path.iter().map(|name| LeafStep::Field((*name).to_owned()));
    LeafPath(steps.collect())
}

/// Every shape serde has comes back as it was written, and what is typed already is left alone.
#[test]
fn a_value_read_from_any_file_is_the_one_written() {
    let written = sword();
    let typing = typing();
    let whole = LeafPath::default();
    assert_eq!(typing.typed(&whole, &written), written);
    for held in as_files_hold(&written) {
        assert_ne!(held, written, "the file kept every type");
        assert_eq!(typing.typed(&whole, &held), written);
    }
}

/// A newtype is looked through, as the leaves of a sheet are taken.
#[test]
fn a_value_inside_a_component_is_typed_by_its_place() {
    let typing = typing();
    let length = typing.typed(&at(&["blade", "length"]), &Record::Decimal(0.1));
    assert_eq!(length, Record::F32(0.1));

    let mut inside = at(&["blade"]);
    inside.0.push(LeafStep::Field("initial".to_owned()));
    let initial = typing.typed(&inside, &Record::Str("é".to_owned()));
    assert_eq!(initial, Record::Char('é'));
}

/// A field the type does not have, or a value of another type, is not made up.
#[test]
fn what_the_type_does_not_tell_stays_as_written() {
    let typing = typing();
    let value = Record::Decimal(0.1);
    assert_eq!(typing.typed(&at(&["hilt"]), &value), value);
    assert_eq!(typing.typed(&at(&["blade", "notes", "x"]), &value), value);
    let text = Record::Str("long".to_owned());
    assert_eq!(typing.typed(&at(&["blade", "length"]), &text), text);
}
