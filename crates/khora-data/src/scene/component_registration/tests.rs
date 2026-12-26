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

//! How a component's fields merge, as its registration says it.

use khora_core::merge::MergeRule;
use khora_macros::Component;

use super::{registration_of, FieldMerge};

/// A field for each key, and one with none.
#[derive(Debug, Clone, Default, Component)]
#[component(domain = Spatial)]
struct MergedFields {
    #[component(merge = "relative")]
    coins: u8,
    #[component(merge = "relative")]
    weight: f64,
    #[component(merge = "highest", formerly = "best")]
    wave: i32,
    #[component(merge = "keep")]
    title: String,
    #[component(tolerance = 0.25)]
    heat: f32,
    #[component(whole)]
    kit: Vec<u32>,
    level: i32,
}

fn merge_of(component: &str) -> &'static [FieldMerge] {
    registration_of(component).expect("it is registered").merge
}

/// A field that declares nothing, with the rule given.
fn ruled(field: &'static str, rule: MergeRule, range: Option<(i128, i128)>) -> FieldMerge {
    FieldMerge {
        field,
        rule,
        tolerance: 0.0,
        whole: false,
        range,
    }
}

/// Each key reaches the registration, in the fields' order; a field with none has no entry.
#[test]
fn a_registration_says_how_each_field_that_declares_a_key_merges() {
    assert_eq!(
        merge_of("MergedFields"),
        [
            ruled("coins", MergeRule::Relative, Some((0, 255))),
            ruled("weight", MergeRule::Relative, None),
            ruled(
                "wave",
                MergeRule::Highest,
                Some((i32::MIN.into(), i32::MAX.into()))
            ),
            ruled("title", MergeRule::Keep, None),
            FieldMerge {
                tolerance: 0.25,
                ..ruled("heat", MergeRule::Keep, None)
            },
            FieldMerge {
                whole: true,
                ..ruled("kit", MergeRule::Keep, None)
            },
        ]
    );
}

/// A tenth of a millimetre and a ten-thousandth of a radian are no move.
#[test]
fn a_transform_tolerates_what_no_one_sees() {
    let tolerated = |field| FieldMerge {
        tolerance: 0.0001,
        ..ruled(field, MergeRule::Keep, None)
    };
    assert_eq!(
        merge_of("Transform"),
        ["translation", "rotation", "scale"].map(tolerated)
    );
}
