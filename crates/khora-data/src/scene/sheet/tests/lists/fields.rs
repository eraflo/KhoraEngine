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

//! What an element is made of, merged: a variant's fields, a wrapped rule, a field one side lacks.

use crate::scene::record::{Record, VariantPayload};
use crate::scene::sheet::parts::merged;

fn fields(held: &[(&str, i64)]) -> Vec<(String, Record)> {
    let held = held.iter();
    held.map(|(name, value)| ((*name).to_owned(), Record::I64(*value)))
        .collect()
}

fn item(held: &[(&str, i64)]) -> Record {
    Record::Struct {
        name: "Item".to_owned(),
        fields: fields(held),
    }
}

fn tool(variant: &str, held: &[(&str, i64)]) -> Record {
    Record::Variant {
        enum_name: "Tool".to_owned(),
        variant: variant.to_owned(),
        payload: VariantPayload::Struct(fields(held)),
    }
}

#[test]
fn a_variant_both_sides_changed_is_merged_by_its_fields() {
    let blade = |wear, damage| tool("Blade", &[("wear", wear), ("damage", damage)]);
    let both = merged(&blade(0, 1), &blade(5, 1), &blade(0, 9));
    assert_eq!(both, (blade(5, 9), false));
    let bow = tool("Bow", &[("wear", 0), ("damage", 2)]);
    let apart = merged(&blade(0, 1), &bow, &blade(0, 9));
    assert_eq!(apart, (bow, true));
}

/// A rule is seen through the type a game wraps it in, which the result keeps.
#[test]
fn a_wrapped_counter_counts_in_an_element() {
    let wrap = |name: &str, value| Record::Newtype {
        name: name.to_owned(),
        value: Box::new(value),
    };
    let kills = |kills| {
        let counter = wrap("khora.Counter", Record::I64(kills));
        Record::Seq(vec![wrap("Kills", counter)])
    };
    assert_eq!(merged(&kills(5), &kills(8), &kills(7)), (kills(10), false));
}

#[test]
fn a_field_the_patch_gave_an_element_is_there() {
    let was = item(&[("wear", 0), ("price", 10)]);
    let held = item(&[("wear", 5), ("price", 10)]);
    let today = item(&[("price", 8), ("wear", 0), ("weight", 2)]);
    let expected = item(&[("price", 8), ("wear", 5), ("weight", 2)]);
    assert_eq!(merged(&was, &held, &today), (expected, false));
}
