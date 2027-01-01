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

//! The rules a script gives its fields.

use khora_core::merge::MergeRule;
use khora_core::script::{ErgonType, ScriptValue};

use super::scripts::{
    a_struct, chest_field, chest_level, layout, list_of, struct_of, texts, Field, CHEST,
};
use super::*;
use crate::ecs::PackedLayout;
use crate::scene::{SceneEncoding, TextEncoding};

/// The value of a pair of whole numbers.
fn pair([a, b]: [i64; 2]) -> ScriptValue {
    a_struct(&[("a", ScriptValue::Int(a)), ("b", ScriptValue::Int(b))])
}

/// A chest of one field per rule, in this order.
fn ruled() -> PackedLayout {
    let pair_type = struct_of("Pair", &[("a", ErgonType::Int), ("b", ErgonType::Int)]);
    let fields: [Field; 6] = [
        ("gold", ErgonType::Int, ScriptValue::Int(0)),
        ("time", ErgonType::Duration, ScriptValue::Float(0.0)),
        ("wave", ErgonType::Int, ScriptValue::Int(0)),
        ("notes", list_of(ErgonType::Str), texts(&[])),
        ("pair", pair_type, pair([0, 0])),
        ("level", ErgonType::Int, ScriptValue::Int(0)),
    ];
    layout(&fields).with_merges(vec![
        Some(MergeRule::Relative),
        Some(MergeRule::Relative),
        Some(MergeRule::Highest),
        Some(MergeRule::Keep),
        Some(MergeRule::Keep),
        None,
    ])
}

/// A list and a struct kept whole are the player's, though the two changes do not meet.
#[test]
fn a_field_of_a_script_follows_the_rule_it_gives() {
    let of = |gold, time, wave, notes: &[&str], both| {
        let values = [
            ("gold", ScriptValue::Int(gold)),
            ("time", ScriptValue::Float(time)),
            ("wave", ScriptValue::Int(wave)),
            ("notes", texts(notes)),
            ("pair", pair(both)),
            ("level", ScriptValue::Int(gold)),
        ];
        chest_level(ruled(), &values)
    };
    let (merged, report) = laid(
        &of(100, 1.0, 3, &["a"], [1, 1]),
        &of(130, 1.5, 4, &["a", "b"], [5, 1]),
        &of(150, 2.0, 6, &["a", "c"], [1, 5]),
    );

    let held = |field| chest_field(&merged, field);
    assert_eq!(held("gold"), ScriptValue::Int(180), "relative");
    assert_eq!(held("time"), ScriptValue::Float(2.5), "relative");
    assert_eq!(held("wave"), ScriptValue::Int(6), "highest");
    assert_eq!(held("notes"), texts(&["a", "b"]), "kept");
    assert_eq!(held("pair"), pair([5, 1]), "kept");
    assert_eq!(held("level"), ScriptValue::Int(130), "no rule");
    let mut told: Vec<&str> = report.iter().map(|entry| entry.path.as_str()).collect();
    told.sort_unstable();
    assert_eq!(told, ["level", "notes", "pair"], "{report:?}");
}

/// The script gained or lost a rule since the save: its player played under the former one.
#[test]
fn the_rule_that_counts_is_the_saves() {
    let gold = [("gold", ErgonType::Int, ScriptValue::Int(0))];
    let of = |rule, gold_held| {
        let layout = layout(&gold).with_merges(vec![rule]);
        chest_level(layout, &[("gold", ScriptValue::Int(gold_held))])
    };
    let relative = Some(MergeRule::Relative);
    for (saved, of_today, expected) in [(relative, None, 180), (None, relative, 130)] {
        let today = of(of_today, 150);
        let (merged, report) = laid(&of(saved, 100), &of(saved, 130), &today);
        assert_eq!(chest_field(&merged, "gold"), ScriptValue::Int(expected));
        let told = [entry(1, CHEST, "gold", ReportKind::BothChanged)];
        let told: &[ReportEntry] = if saved.is_some() { &[] } else { &told };
        assert_eq!(report, told);
        assert_eq!(merged.declared, today.declared, "the level's rule stands");
    }
}

/// A file holds the rule: the world it opens in knows it, and writes it again.
#[test]
fn a_rule_is_written_with_its_field() {
    let record = chest_level(ruled(), &[]);
    let declared = &record.declared[0].fields;
    let rules: Vec<_> = declared.iter().map(|field| field.merge).collect();
    let expected: Vec<_> = (0..declared.len())
        .map(|slot| ruled().merge(slot))
        .collect();
    assert_eq!(
        rules[..3],
        [
            Some(MergeRule::Relative),
            Some(MergeRule::Relative),
            Some(MergeRule::Highest)
        ]
    );
    assert_eq!(rules, expected);

    let bytes = TextEncoding.encode(&record).expect("encodes");
    let read = TextEncoding.decode(&bytes).expect("decodes");
    assert_same_world(&edited(&read, |_| {}), &record);
}
