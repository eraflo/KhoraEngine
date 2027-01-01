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

//! `[Merge(rule)]`: what a saved game and a patched level make of a field both changed.
//!
//! Written beside the attributes the inspector reads, on the same fields, and carried to the
//! component as the field's `merge`.

use super::HOSTS;
use crate::support::{build, declared, declared_field, refused_at};
use khora_core::merge::MergeRule;

/// The types a rule that computes applies to.
const NUMBERS: [&str; 4] = [
    "int held = 1;",
    "float held = 1.5;",
    "Duration held = 2s;",
    "Angle held = 90deg;",
];

/// The types it does not: an optional and a list of numbers among them.
const OTHERS: [&str; 6] = [
    "bool held = true;",
    "string held = \"\";",
    "int? held;",
    "int[] held;",
    "Vec3 held = Vec3(0.0, 0.0, 0.0);",
    "Loot held = Loot { value: 1 };",
];

#[test]
fn a_rule_is_carried_to_the_declared_field() {
    let numbers = NUMBERS.iter().flat_map(|field| {
        let rules = [MergeRule::Relative, MergeRule::Highest, MergeRule::Keep];
        rules.map(|rule| (*field, rule))
    });
    let others = OTHERS.iter().map(|field| (*field, MergeRule::Keep));
    for (written, rule) in numbers.chain(others) {
        for (_, host, component) in HOSTS {
            let program = build(&host(&format!("[Merge({rule:?})] {written}")));
            let stats = declared(&program, component);
            assert_eq!(declared_field(stats, "held").merge, Some(rule), "{written}");
            assert_eq!(declared_field(stats, "other").merge, None, "{written}");
        }
    }
    // Beside the others, and it is none of the inspector's.
    let (_, host, component) = HOSTS[0];
    let program = build(&host(
        "[Range(0, 9)] [Merge(Relative)] [Tooltip(\"Coins\")] int held = 1;",
    ));
    let held = declared_field(declared(&program, component), "held");
    assert_eq!(held.merge, Some(MergeRule::Relative));
    assert!(held.hints.range.is_some() && held.hints.tooltip.is_some());
}

/// Each refusal sits on the attribute and says what to write.
#[test]
fn a_rule_that_does_not_apply_is_refused_at_itself() {
    for (_, host, _) in HOSTS {
        for rule in ["[Merge(Relative)]", "[Merge(Highest)]"] {
            for written in OTHERS {
                let source = host(&format!("{rule} {written}"));
                refused_at(&source, rule, &["int", "duration", "angle"]);
            }
        }
        for unread in [
            "[Merge]",
            "[Merge()]",
            "[Merge(Lowest)]",
            "[Merge(relative)]",
            "[Merge(List)]",
            "[Merge(1)]",
            "[Merge(\"Keep\")]",
            "[Merge(Keep, Highest)]",
        ] {
            let source = host(&format!("{unread} int held = 1;"));
            refused_at(&source, unread, &["Keep", "Relative", "Highest"]);
        }
        let (first, second) = ("[Merge(Relative)]", "[Merge(Highest)]");
        let source = host(&format!("{first} {second} int held = 1;"));
        refused_at(&source, second, &["`[Merge]`", "given twice"]);
    }
}
