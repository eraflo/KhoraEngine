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

//! What a sheet takes for an unchanged value.

use super::*;

/// A struct named `Probe` holding `fields`, in order.
fn probe(fields: &[(&str, Record)]) -> Record {
    Record::Struct {
        name: "Probe".to_owned(),
        fields: fields
            .iter()
            .map(|(field, value)| ((*field).to_owned(), value.clone()))
            .collect(),
    }
}

/// A map from each name of `entries` to its number.
fn map(entries: &[(&str, i64)]) -> Record {
    Record::Map(
        entries
            .iter()
            .map(|(key, value)| (Record::Str((*key).to_owned()), Record::I64(*value)))
            .collect(),
    )
}

/// The same NaN is the same value, however deep it sits.
#[test]
fn an_unchanged_nan_is_no_change() {
    let holding = |reading| {
        let list = Record::Seq(vec![Record::Some(Box::new(Record::F64(reading)))]);
        probe(&[("reading", Record::F32(f32::NAN)), ("list", list)])
    };

    assert!(same(&holding(f64::NAN), &holding(f64::NAN)));
    assert!(!same(&holding(f64::NAN), &holding(1.0)));
}

/// Were it no change, `0.0` would load where `-0.0` was saved.
#[test]
fn a_change_of_sign_of_zero_is_a_change() {
    let reading = |value| probe(&[("reading", Record::F32(value))]);

    assert!(!same(&reading(0.0), &reading(-0.0)));
    assert!(same(&reading(-0.0), &reading(-0.0)));
}

/// A map is what it holds, not the order it was written in.
#[test]
fn a_map_written_in_another_order_is_no_change() {
    assert!(same(
        &map(&[("sword", 1), ("key", 2)]),
        &map(&[("key", 2), ("sword", 1)])
    ));
    assert!(!same(
        &map(&[("sword", 1), ("key", 2)]),
        &map(&[("key", 1), ("sword", 2)])
    ));
}

/// Two structs or variants of different names are two values, whatever they hold.
#[test]
fn a_value_of_another_name_is_a_change() {
    let variant = |name: &str| Record::Variant {
        enum_name: "Shape".to_owned(),
        variant: name.to_owned(),
        payload: VariantPayload::Struct(vec![("size".to_owned(), Record::F32(1.0))]),
    };
    assert!(same(&variant("Box"), &variant("Box")));
    assert!(!same(&variant("Box"), &variant("Ball")));

    let other = Record::Struct {
        name: "Gauge".to_owned(),
        fields: vec![("reading".to_owned(), Record::U64(1))],
    };
    assert!(!same(&probe(&[("reading", Record::U64(1))]), &other));
}
