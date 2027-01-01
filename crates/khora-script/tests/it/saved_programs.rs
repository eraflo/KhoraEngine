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

//! A compiled program's saved form: it reads back equal, and one missing a
//! field is refused by name instead of read with a value nobody wrote.

use std::collections::BTreeSet;

use khora_script::vm::Program;
use khora_script::{compile_module, Diagnostic, MemoryLoader, ENGINE_COMPONENTS_MODULE};
use serde_json::Value as Json;

/// The engine module, as the mirror would serve it.
const ENGINE: &str = "component Health { int current; int max; }
component Dead { float since; }
";

/// A module that fills every table a program holds.
const SOURCE: &str = r#"
struct Loot { int value = 1; }
event Damaged(int amount, Entity source);
component Stats {
    [Header("Combat")] [Range(0, 100)] [Tooltip("How hard it hits")] int power = 10;
    Loot loot = Loot { value: 2 };
}
[Critical] [Budget(0.2ms)] [Rate(10hz)]
behavior Guard {
    int alarms = 3;
    string shout = "halt";
    every 0.5s { alarms += 1; }
    state Idle {
        after 2s => become Chase(5);
    }
    state Chase(int prey) {
        int missed = 0;
        void Update(float dt) { missed += prey; }
    }
    on Damaged(int amount, Entity source) { alarms -= amount; }
    async void Patrol() { await 1s; alarms = 0; }
}
system Sweeper {
    int seen = 0;
    void Update(float dt) {
        foreach (Entity e, Health h) without Dead {
            if (e.Has(Stats)) { seen += h.current; }
        }
    }
}
fn string Fire(Stamp bullet, Entity target, int count) {
    Spawn(bullet, Health { current: 7 }, at: Vec3(0.0, 0.0, 0.0));
    target.Set(Health { max: count });
    return $"fired {count}";
}
"#;

/// Places holding an `Option`, which serde reads as `None` when absent.
const OPTIONAL: &[&str] = &[
    "behaviors.schedule.budget",
    "behaviors.schedule.rate",
    "behaviors.timers.state",
    "declared.fields.hints.header",
    "declared.fields.hints.range",
    "declared.fields.hints.tooltip",
    "declared.fields.merge",
    "spawns.stamp",
];

/// The kinds of record a program is made of, by the place of one of their keys.
const RECORDS: &[&str] = &[
    "functions.sites.locals.scope",
    "behaviors.structs.fields",
    "behaviors.states.defaults",
    "behaviors.timers.member",
    "behaviors.schedule.critical",
    "structs.defaults",
    "patches.component",
    "spawns.patches",
    "formats.pieces",
    "declared.fields.hints",
    "queries.none",
    "events.params",
];

fn build() -> Program {
    let loader = MemoryLoader::new()
        .with(ENGINE_COMPONENTS_MODULE, ENGINE)
        .with(
            "main.erg",
            format!("import \"{ENGINE_COMPONENTS_MODULE}\";\n{SOURCE}"),
        );
    let result = compile_module(&loader, "main.erg");
    let errors: Vec<&Diagnostic> = result.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "should compile: {errors:?}");
    result.program.expect("a program with no errors")
}

/// Whether `key` names an enum's variant, not a field: `LoadConst`, `Scalar`.
fn is_variant(key: &str) -> bool {
    key.starts_with(char::is_uppercase)
}

/// Lists every field under `json`: its place (the names on the way to it) and
/// the pointer to the first one found there.
fn fields(json: &Json, place: &str, pointer: &str, found: &mut Vec<(String, String)>) {
    match json {
        Json::Object(entries) => {
            for (key, value) in entries {
                let place = if place.is_empty() {
                    key.clone()
                } else {
                    format!("{place}.{key}")
                };
                let pointer = format!("{pointer}/{key}");
                if !is_variant(key) && found.iter().all(|(known, _)| *known != place) {
                    found.push((place.clone(), pointer.clone()));
                }
                fields(value, &place, &pointer, found);
            }
        }
        Json::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                fields(item, place, &format!("{pointer}/{index}"), found);
            }
        }
        _ => {}
    }
}

/// `json` with the field at `pointer` taken out, and that field's name.
fn without(json: &Json, pointer: &str) -> (Json, String) {
    let mut json = json.clone();
    let (parent, key) = pointer.rsplit_once('/').expect("a pointer names a field");
    json.pointer_mut(parent)
        .and_then(Json::as_object_mut)
        .and_then(|record| record.remove(key))
        .expect("the field was there");
    (json, key.to_owned())
}

/// **A program missing a field is refused**, naming the field.
///
/// Whole, it reads back equal. Then every field of every kind of record it is
/// made of is taken out in turn, one at a time; only an `Option` may be absent.
#[test]
fn a_program_missing_a_field_is_refused() {
    let written = build();
    let whole = serde_json::to_value(&written).expect("a program serializes");
    let read: Program = serde_json::from_value(whole.clone()).expect("and reads back");
    assert_eq!(read, written);

    let mut found = Vec::new();
    fields(&whole, "", "", &mut found);
    let places: BTreeSet<&str> = found.iter().map(|(place, _)| place.as_str()).collect();
    for expected in RECORDS.iter().chain(OPTIONAL) {
        assert!(places.contains(expected), "the source writes no {expected}");
    }
    for (table, value) in whole.as_object().expect("a program is an object") {
        let empty = value.as_array().is_some_and(Vec::is_empty) || value.as_u64() == Some(0);
        assert!(!empty, "the source leaves `{table}` empty");
    }

    let mut accepted = Vec::new();
    for (place, pointer) in &found {
        if OPTIONAL.contains(&place.as_str()) {
            continue;
        }
        let (partial, key) = without(&whole, pointer);
        match serde_json::from_value::<Program>(partial) {
            Ok(_) => accepted.push(place),
            Err(refusal) => assert!(
                refusal.to_string().contains(&format!("`{key}`")),
                "refused without `{place}`, but not for it: {refusal}"
            ),
        }
    }
    assert!(accepted.is_empty(), "read back without: {accepted:#?}");
}
