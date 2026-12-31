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

//! A value shared by the copies of a record, until one of them is written.

use super::*;

/// A value that holds others, so that a copy of its top alone would show.
fn nested() -> Record {
    structure(
        "Outer",
        vec![("inner", structure("Inner", vec![("count", Record::U64(1))]))],
    )
}

/// Sets the `count` inside [`nested`].
fn count(value: &mut Record, to: u64) {
    let Record::Struct { fields, .. } = value else {
        panic!("a struct: {value:?}");
    };
    let Record::Struct { fields, .. } = &mut fields[0].1 else {
        panic!("a struct inside: {fields:?}");
    };
    fields[0].1 = Record::U64(to);
}

#[test]
fn a_value_written_through_one_copy_leaves_the_others() {
    let first = SharedRecord::from(nested());
    let mut second = first.clone();
    let third = second.clone();
    count(&mut second, 9);

    assert_eq!(*first, nested());
    assert_eq!(first, third);
    let inner = field_of(field_of(&second, "inner"), "count");
    assert_eq!(*inner, Record::U64(9));
}

#[test]
fn a_value_taken_out_of_one_copy_leaves_the_others() {
    let first = SharedRecord::from(nested());
    let mut taken = first.clone().into_record();
    count(&mut taken, 9);
    assert_eq!(*first, nested());
    // Its last holder gives the value itself.
    assert_eq!(first.into_record(), nested());
}

/// A file holds the value: nothing in it says it was shared.
#[test]
fn a_shared_value_is_written_as_the_value() {
    let shared = SharedRecord::from(nested());
    let text = serde_json::to_string(&shared).expect("writes");
    assert_eq!(text, serde_json::to_string(&nested()).expect("writes"));
    let back: SharedRecord = serde_json::from_str(&text).expect("reads");
    let plain: Record = serde_json::from_str(&text).expect("reads");
    assert_eq!(back.into_record(), plain);
}
