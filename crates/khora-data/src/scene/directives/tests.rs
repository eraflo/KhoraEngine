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

//! The file of a studio's directives: what it holds, and what refuses it as a whole.

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::{Directive, Directives};
use crate::scene::{LevelSource, NoLevels};

/// A file with one directive of each kind.
const ONE_OF_EACH: &str = r#"
[
    Forget(name: "chest is lighter", level: "scenes/cave.kscene", entity: 0x1f3a, component: "RigidBody", path: "mass"),
    Moved(name: "the boss goes to the tower", entity: 0x77, from: "scenes/cave.kscene", to: "scenes/tower.kscene"),
    Default(name: "armour starts at 50", component: "Health", path: "armour", value: 50),
]
"#;

/// Returns why `text` is refused.
#[track_caller]
fn refused(text: &str) -> String {
    match Directives::parse(text) {
        Ok(read) => panic!("it is read: {read:?}"),
        Err(why) => why,
    }
}

/// **A file is read in its order**, each directive by its name.
#[test]
fn a_file_of_directives_is_read_in_its_order() {
    let read = Directives::parse(ONE_OF_EACH).expect("it reads");

    let names: Vec<&str> = read.names().collect();
    let expected = [
        "chest is lighter",
        "the boss goes to the tower",
        "armour starts at 50",
    ];
    assert_eq!(names, expected);
    assert!(!read.is_empty());
}

/// **A file of no directive is empty**, not wrong.
#[test]
fn a_file_of_no_directive_is_empty() {
    let read = Directives::parse("[]").expect("it reads");

    assert!(read.is_empty());
    assert_eq!(read.names().count(), 0);
}

/// **The value to forget may be the whole component**: its path is then left out.
#[test]
fn a_path_to_forget_may_be_left_out() {
    let text = r#"[Forget(name: "a", level: "a.kscene", entity: 1, component: "Name")]"#;

    let read = Directives::parse(text).expect("it reads");

    assert_eq!(read.names().collect::<Vec<_>>(), ["a"]);
}

/// **A value is written as a text scene writes one**: a number, a word, a position, a variant.
#[test]
fn a_value_to_start_at_may_be_of_any_shape() {
    let values = [
        "-2.5",
        "true",
        r#""steel""#,
        r#"[1, 2]"#,
        r#"{"x": 1.0, "y": 2.0, "z": 3.0}"#,
        r#"{"Beast": {"claws": 3}}"#,
    ];
    for value in values {
        let text =
            format!(r#"[Default(name: "a", component: "Health", path: "armour", value: {value})]"#);

        let read = Directives::parse(&text);

        assert!(read.is_ok(), "{value}: {read:?}");
    }
}

/// **A file that does not parse is refused whole**, one directive in it wrong or all of it.
#[test]
fn a_file_that_does_not_parse_is_refused() {
    let sound = r#"Moved(name: "a", entity: 1, from: "a.kscene", to: "b.kscene")"#;
    assert!(Directives::parse(&format!("[{sound}]")).is_ok());
    let wrong = [
        ("a list left open", format!("[{sound}")),
        ("no list", "nothing of the sort".to_owned()),
        (
            "a kind there is not",
            format!(r#"[{sound}, Erased(name: "b")]"#),
        ),
        ("a field there is not", {
            let field = sound.replace("entity: 1", "entity: 1, since: 3");
            format!("[{field}]")
        }),
        (
            "a field left out",
            format!("[{}]", sound.replace("entity: 1, ", "")),
        ),
    ];
    for (what, text) in wrong {
        assert!(!refused(&text).is_empty(), "{what}");
    }
}

/// **Two directives of one name are refused**, whatever their kinds: a save notes names.
#[test]
fn two_directives_of_one_name_are_refused() {
    let text = r#"[
        Forget(name: "twice", level: "a.kscene", entity: 1, component: "Name"),
        Moved(name: "twice", entity: 1, from: "a.kscene", to: "b.kscene"),
    ]"#;

    let why = refused(text);

    assert!(why.contains("twice"), "{why}");
}

/// **A directive without a name is refused.**
#[test]
fn an_empty_name_is_refused() {
    let named = r#"[Forget(name: "a", level: "a.kscene", entity: 1, component: "Name")]"#;
    assert!(Directives::parse(named).is_ok());

    let why = refused(&named.replace(r#""a""#, r#""""#));

    assert!(why.contains("name"), "{why}");
}

/// **An entity moved from a level to itself is refused**, the directive named.
#[test]
fn an_entity_moved_to_its_own_level_is_refused() {
    let text = r#"[Moved(name: "in a circle", entity: 1, from: "a.kscene", to: "a.kscene")]"#;

    let why = refused(text);

    assert!(why.contains("in a circle"), "{why}");
}

/// **A directive tells its name**, whatever it says.
#[test]
fn a_directive_tells_its_name() {
    let entity = PersistentId::authored(1);
    let forget = Directive::Forget {
        name: "lighter".to_owned(),
        level: "a.kscene".to_owned(),
        entity,
        component: "RigidBody".to_owned(),
        path: None,
    };
    let moved = Directive::Moved {
        name: "elsewhere".to_owned(),
        entity,
        from: "a.kscene".to_owned(),
        to: "b.kscene".to_owned(),
    };

    assert_eq!(
        [&forget, &moved].map(Directive::name),
        ["lighter", "elsewhere"]
    );
}

/// **Levels of no project are named by their uuid alone**, and no studio says anything of them.
#[test]
fn levels_of_no_project_are_named_by_their_uuid_alone() {
    let cave = AssetUUID::new_v5("scenes/cave.kscene");

    assert_eq!(NoLevels.level_named(&cave.to_string()), Some(cave));
    assert_eq!(NoLevels.level_named("scenes/cave.kscene"), None);
    assert_eq!(NoLevels.directives(), Ok(Directives::default()));
}
