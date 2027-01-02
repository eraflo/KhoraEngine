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

//! A game save's sheet in a file: its text form, every encoding of it, and the
//! damaged and hostile files a reader refuses.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_data::ecs::{Light, Name, Transform};
use khora_data::scene::{
    capture_save, compose, prepare_game, ChildOrder, Digest, ImprintRecord, LoadFailure, NoStamps,
    Outline, Placed, Redeclared, RemovedComponents, SaveRecord, Sheet, TraitColumn,
};
use serde_json::{json, Value};

use super::sheet_edits::{column, path};
use super::*;

/// The identity `n`, authored.
fn id(n: u64) -> PersistentId {
    PersistentId::authored(n)
}

fn text(value: &str) -> Record {
    Record::Str(value.to_owned())
}

/// A record of `entity` holding `component` alone.
fn holding(entity: PersistentId, component: &str, value: Record) -> SceneRecord {
    SceneRecord {
        entities: vec![entity],
        pages: vec![PageRecord {
            components: vec![component.to_owned()],
            rows: vec![entity],
            columns: vec![vec![value.into()]],
        }],
        ..SceneRecord::default()
    }
}

/// The declaration of `Motto`, a script's component whose one field holds text.
fn declarations() -> Vec<khora_data::scene::DeclaredRecord> {
    use super::declared_components::{attach, declare, field};
    use khora_core::script::ScriptValue;
    use khora_data::ecs::{FieldKind, SemanticDomain};
    let mut world = World::new();
    let line = field(
        "line",
        FieldKind::Value,
        ScriptValue::Str("ready".to_owned()),
    );
    declare(&mut world, "Motto", SemanticDomain::Script, vec![line]);
    let entity = world.spawn(());
    attach(&mut world, entity, "Motto", ScriptValue::Unit);
    capture_world(&world).expect("captures").declared
}

/// A sheet with every part, its values strings: every encoding reads them back as written.
fn full_sheet() -> Sheet {
    let was = TraitColumn {
        component: "Diary".to_owned(),
        path: path(&["entry", "<Written>", "line"]),
        rows: vec![id(1), id(2)],
        below: vec![Digest::of(&text("a")), Digest::of(&text("b"))],
        values: vec![text("c"), text("d")],
        was: vec![text("a"), text("b")],
    };
    let whole = column("Name", &[], id(1), &text("Guard"), text("Captain"));
    Sheet {
        traits: vec![was, whole],
        drawn: holding(id(7), "Name", text("Made")),
        added: holding(id(1), "Motto", text("calm")),
        removed: vec![RemovedComponents {
            entity: id(2),
            components: vec!["Light".to_owned(), "Tag".to_owned()],
        }],
        erased: vec![id(3), id(4)],
        orders: vec![
            ChildOrder {
                parent: None,
                placed: vec![Placed {
                    child: id(2),
                    after: None,
                    before: None,
                }],
            },
            ChildOrder {
                parent: Some(id(1)),
                placed: vec![Placed {
                    child: id(7),
                    after: Some(id(5)),
                    before: Some(id(6)),
                }],
            },
        ],
        witnesses: holding(id(1), "Diary", text("whole")),
        declared: declarations(),
        redeclared: vec![Redeclared {
            component: "Motto".to_owned(),
            below: Digest::of(&text("before")),
        }],
    }
}

/// A save with every part, and two imprints: one with every difference, one with none.
fn full_save() -> SaveRecord {
    let imprint = |root, sheet| ImprintRecord {
        root: id(root),
        stamp: AssetUUID::new(),
        sheet,
    };
    SaveRecord {
        level: Some(AssetUUID::new()),
        over: Some(Digest::of(&text("the level"))),
        sheet: full_sheet(),
        imprints: vec![imprint(8, full_sheet()), imprint(9, Sheet::default())],
        outlines: vec![
            Outline {
                root: id(8),
                bearers: vec![id(81), id(82)],
                traveller: None,
            },
            Outline {
                root: id(9),
                bearers: Vec::new(),
                traveller: Some("hero".to_owned()),
            },
        ],
    }
}

/// A level of two entities, and the save of a game that moved both: one column of two rows.
fn moved() -> (SceneRecord, SaveRecord) {
    let mut world = World::new();
    let pair = ["A", "B"].map(|name| {
        let placed = (Transform::identity(), Name::new(name), Light::point());
        let entity = world.spawn(placed);
        world.mark_authored(entity).expect("authored");
        entity
    });
    let level = capture_world(&world).expect("captures");
    for entity in pair {
        let mut place = world.get_mut::<Transform>(entity).expect("placed");
        place.translation = Vec3::new(1.0, 2.0, 3.0);
    }
    let save = capture_save(&world, AssetUUID::new(), &level, &NoStamps).expect("saves");
    assert_eq!(save.sheet.traits.len(), 1);
    assert_eq!(save.sheet.traits[0].rows.len(), 2);
    (level, save)
}

/// `save` brought over `level` into a world of its own.
fn load(level: &SceneRecord, save: &SaveRecord) -> Result<World, LoadFailure> {
    let mut world = World::new();
    let record = compose(level, save, &NoStamps)?;
    prepare_game(&mut world, &record)?.commit(&mut world, Identity::Keep);
    Ok(world)
}

/// `save` as the JSON its text form is.
fn as_json(save: &SaveRecord) -> Value {
    let bytes = TextEncoding.encode_save(save).expect("encodes");
    serde_json::from_slice(&bytes).expect("the text form is JSON")
}

/// The save `json` spells, if it is one.
fn from_json(json: &Value) -> Result<SaveRecord, khora_data::scene::EncodingError> {
    TextEncoding.decode_save(json.to_string().as_bytes())
}

/// `save` without its declarations: a self-describing form reads their
/// defaults as plain maps, equal only once a world declares them.
fn comparable(save: &SaveRecord) -> SaveRecord {
    let mut save = save.clone();
    save.sheet.declared.clear();
    for imprint in &mut save.imprints {
        imprint.sheet.declared.clear();
    }
    save
}

/// The components each sheet of `save` declares, by name, with their fields'.
fn declared_in(save: &SaveRecord) -> Vec<Vec<(String, Vec<String>)>> {
    let sheets = save.imprints.iter().map(|imprint| &imprint.sheet);
    std::iter::once(&save.sheet)
        .chain(sheets)
        .map(|sheet| {
            let named = sheet.declared.iter().map(|declared| {
                let fields = declared.fields.iter().map(|field| field.name.clone());
                (declared.name.clone(), fields.collect())
            });
            named.collect()
        })
        .collect()
}

/// Every encoding gives back every part of a sheet, an imprint's own included.
#[test]
fn every_encoding_keeps_every_part_of_a_sheet() {
    let save = full_save();
    let mut scene = holding(id(6), "Name", text("Level"));
    scene.imprints = save.imprints.clone();
    for (name, encoding) in every_encoding() {
        let bytes = encoding
            .encode_save(&save)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let back = encoding
            .decode_save(&bytes)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(comparable(&back), comparable(&save), "{name}: a save");
        assert_eq!(declared_in(&back), declared_in(&save), "{name}: declared");
        if name == "compact" {
            assert_eq!(back, save, "compact keeps every value's type");
        }

        let back = SaveRecord {
            imprints: through(&scene, name, encoding).imprints,
            ..save.clone()
        };
        assert_eq!(comparable(&back), comparable(&save), "{name}: a scene");
        assert_eq!(declared_in(&back), declared_in(&save), "{name}: declared");
    }
}

/// The digest of the text `value`, as a file spells it.
fn hex(value: &str) -> String {
    let Digest(bytes) = Digest::of(&text(value));
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The text form of a component declared again: its name, and the digest of
/// the declaration the level had.
#[test]
fn a_component_declared_again_is_written_with_the_digest_of_the_former() {
    let json = as_json(&full_save());
    let redeclared = json!([{"component": "Motto", "below": hex("before")}]);
    assert_eq!(json["sheet"]["redeclared"], redeclared);
    assert_eq!(json["imprints"][0]["sheet"]["redeclared"], redeclared);
}

/// The text form of a value's column, key by key: what a person reads in a file.
#[test]
fn a_column_is_written_as_text_with_its_path_and_digests() {
    let save = full_save();
    let json = as_json(&save);

    assert_eq!(json["level"], json!(save.level));
    let column = json!({
        "component": "Diary",
        "path": ["entry", {"variant": "Written"}, "line"],
        "rows": [1, 2],
        "below": [hex("a"), hex("b")],
        "values": ["c", "d"],
        "was": ["a", "b"],
    });
    assert_eq!(json["sheet"]["traits"][0], column);
    let whole = &json["sheet"]["traits"][1];
    assert_eq!(whole["path"], json!([]), "the whole component");
    assert_eq!(whole["values"], json!(["Captain"]));
    assert_eq!(json["imprints"][0]["sheet"]["traits"][0], column);
}

/// A sheet is written with the parts it has, and one with none is not written at all.
#[test]
fn a_part_that_holds_nothing_is_not_written() {
    let mut save = full_save();
    let keys = |json: &Value| -> Vec<String> {
        let object = json.as_object().expect("a sheet is an object");
        let mut keys: Vec<String> = object.keys().cloned().collect();
        keys.sort();
        keys
    };
    let every = [
        "added",
        "declared",
        "drawn",
        "erased",
        "orders",
        "redeclared",
        "removed",
        "traits",
        "witnesses",
    ];
    assert_eq!(keys(&as_json(&save)["sheet"]), every);

    save.sheet = Sheet {
        erased: vec![id(3)],
        ..Sheet::default()
    };
    let json = as_json(&save);
    assert_eq!(json["sheet"], json!({"erased": [3]}));
    assert_eq!(keys(&json["imprints"][1]), ["root", "stamp"], "left alone");
    let back = from_json(&json).unwrap_or_else(|e| panic!("it does not read: {e}"));
    assert_eq!(comparable(&back), comparable(&save));
}

/// A place names the sibling its child comes before when it has one, and has no key for it otherwise.
#[test]
fn a_place_is_written_with_the_siblings_around_it() {
    let json = as_json(&full_save());
    let orders = json!([
        {"parent": null, "placed": [{"child": 2, "after": null}]},
        {"parent": 1, "placed": [{"child": 7, "after": 5, "before": 6}]},
    ]);
    assert_eq!(json["sheet"]["orders"], orders);
    assert_eq!(json["imprints"][0]["sheet"]["orders"], orders);
}

/// What a hostile hand does to a column, given a value of its kind.
type Damage = fn(&mut TraitColumn, Record);

/// A column with fewer or more digests, values or former values than rows is
/// refused: read as far as it goes, a value would land on another entity.
#[test]
fn a_column_of_uneven_lengths_is_refused() {
    let (level, save) = moved();
    assert!(load(&level, &save).is_ok(), "as it was written, it loads");
    let position = save.sheet.traits[0].values[0].clone();
    let damages: [(&str, Damage); 8] = [
        ("no value", |column, _| column.values.clear()),
        ("a value short", |column, _| column.values.truncate(1)),
        ("a value more", |column, value| column.values.push(value)),
        ("no digest", |column, _| column.below.clear()),
        ("a digest short", |column, _| column.below.truncate(1)),
        ("a row short", |column, _| column.rows.truncate(1)),
        ("a row more", |column, _| column.rows.push(id(77))),
        ("a former value for one row", |column, value| {
            column.was = vec![value]
        }),
    ];
    for (what, damage) in damages {
        let mut damaged = save.clone();
        damage(&mut damaged.sheet.traits[0], position.clone());
        assert!(load(&level, &damaged).is_err(), "{what}: it loads");
        for (name, encoding) in every_encoding() {
            let read = encoding
                .encode_save(&damaged)
                .and_then(|bytes| encoding.decode_save(&bytes));
            if let Ok(read) = read {
                assert!(load(&level, &read).is_err(), "{name}, {what}: it loads");
            }
        }

        let mut json = as_json(&save);
        let column = &mut json["sheet"]["traits"][0];
        column["rows"] = json!(damaged.sheet.traits[0].rows);
        for (key, count) in [
            ("below", damaged.sheet.traits[0].below.len()),
            ("values", damaged.sheet.traits[0].values.len()),
            ("was", damaged.sheet.traits[0].was.len()),
        ] {
            let source = if key == "was" { "values" } else { key };
            let first = column[source][0].clone();
            column[key] = Value::Array(vec![first; count]);
        }
        if let Ok(read) = from_json(&json) {
            assert!(load(&level, &read).is_err(), "text, {what}: it loads");
        }
    }
}

/// An imprint whose column has fewer or more of anything than rows is refused,
/// in memory as from a file.
#[test]
fn an_imprints_column_of_uneven_lengths_is_refused() {
    let turret = super::stamp_sample::turret();
    let stamp = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(stamp, turret.record);
    let mut world = World::new();
    let root = khora_data::scene::lay_stamp(&mut world, stamp, &library).expect("instantiates");
    world
        .get_mut::<Transform>(root)
        .expect("placed")
        .translation = Vec3::X;
    let scene = super::stamp_sample::save(&world, &library);
    assert_eq!(scene.imprints[0].sheet.traits.len(), 1);
    let expand = |scene: &SceneRecord| khora_data::scene::expand(scene, &library);
    assert!(expand(&scene).is_ok(), "as it was written, it expands");

    let position = scene.imprints[0].sheet.traits[0].values[0].clone();
    let damages: [(&str, Damage); 5] = [
        ("no value", |column, _| column.values.clear()),
        ("a value more", |column, value| column.values.push(value)),
        ("no digest", |column, _| column.below.clear()),
        ("a row more", |column, _| column.rows.push(id(77))),
        ("two former values", |column, value| {
            column.was = vec![value.clone(), value]
        }),
    ];
    for (what, damage) in damages {
        let mut damaged = scene.clone();
        damage(&mut damaged.imprints[0].sheet.traits[0], position.clone());
        assert!(expand(&damaged).is_err(), "{what}: it expands");
        for (name, encoding) in every_encoding() {
            let read = encoding
                .encode(&damaged)
                .and_then(|bytes| encoding.decode(&bytes));
            if let Ok(read) = read {
                assert!(expand(&read).is_err(), "{name}, {what}: it expands");
            }
        }
    }
}

/// A key no part has is refused wherever it stands, a sheet within a sheet
/// included: dropped, what it held would be lost at the next save.
#[test]
fn an_unknown_key_is_refused_wherever_it_stands() {
    let json = as_json(&full_save());
    assert!(from_json(&json).is_ok(), "as it was written, it reads");
    for place in [
        "",
        "/sheet",
        "/sheet/traits/0",
        "/sheet/traits/0/path/1",
        "/sheet/drawn",
        "/sheet/removed/0",
        "/sheet/redeclared/0",
        "/sheet/orders/0",
        "/sheet/orders/0/placed/0",
        "/imprints/0",
        "/imprints/0/sheet",
    ] {
        for key in ["mystery", "changes", "imprint"] {
            let mut json = json.clone();
            let object = json.pointer_mut(place).and_then(Value::as_object_mut);
            let object = object.unwrap_or_else(|| panic!("no object at `{place}`"));
            object.insert(key.to_owned(), json!([]));
            assert!(from_json(&json).is_err(), "`{key}` at `{place}` is read");
        }
    }
    let mut nested = json.clone();
    nested["sheet"]["sheet"] = json["imprints"][0]["sheet"].clone();
    assert!(from_json(&nested).is_err(), "a sheet within a sheet");
}

/// A step is a field's name or one variant; a digest is 32 hexadecimal digits.
#[test]
fn a_malformed_path_or_digest_is_refused() {
    let json = as_json(&full_save());
    let refuse = |key: &str, value: Value| {
        let mut json = json.clone();
        json["sheet"]["traits"][0][key] = value.clone();
        assert!(from_json(&json).is_err(), "{key}: {value} is read");
    };
    for step in [
        json!(1),
        json!(null),
        json!(["line"]),
        json!({}),
        json!({"field": "line"}),
        json!({"variant": 3}),
        json!({"variant": "Written", "field": "line"}),
    ] {
        refuse("path", json!([step]));
    }
    refuse("path", json!("line"));
    let good = Digest::of(&text("a")).0.map(|byte| format!("{byte:02x}"));
    let good = good.concat();
    for digest in [
        json!(""),
        json!(good[1..]),
        json!(format!("{good}0")),
        json!(format!("g{}", &good[1..])),
        json!(format!("+{}", &good[1..])),
        json!("\u{e9}".repeat(16)),
        json!(7),
        json!(null),
    ] {
        refuse("below", json!([digest, good]));
    }
}

/// **What a save was written over is written as text by its digest**, and has no key when the
/// save does not say it.
#[test]
fn what_a_save_was_written_over_is_written_as_its_digest() {
    let mut save = full_save();
    let json = as_json(&save);
    assert_eq!(json["over"], json!(hex("the level")));
    for spelled in [json!(hex("the level")[1..]), json!(7), json!([1, 2])] {
        let mut json = json.clone();
        json["over"] = spelled.clone();
        assert!(from_json(&json).is_err(), "{spelled} is read");
    }

    save.over = None;

    let json = as_json(&save);
    assert_eq!(json.get("over"), None);
    let back = from_json(&json).unwrap_or_else(|e| panic!("it does not read: {e}"));
    assert_eq!(back.over, None);
}

/// Where the compact `bytes` say if the save has a digest of what it was written over: right
/// after its `level`.
fn place_of_over(bytes: &[u8], level: AssetUUID) -> usize {
    let mut windows = bytes.windows(level.as_bytes().len());
    let level_at = windows.position(|window| window == level.as_bytes());
    level_at.expect("the level is written") + level.as_bytes().len()
}

/// **A compact save keeps what it was written over**, with a level and without: a byte that
/// says if it is there, then the digest.
#[test]
fn a_compact_save_keeps_what_it_was_written_over() {
    let full = full_save();
    let level = full.level.expect("it has one");
    for (known, over) in [
        (Some(level), full.over),
        (Some(level), None),
        (None, full.over),
        (None, None),
    ] {
        let save = SaveRecord {
            level: known,
            over,
            ..full.clone()
        };

        let bytes = CompactEncoding.encode_save(&save).expect("encodes");

        let context = format!("level {known:?}, over {over:?}");
        if known.is_some() {
            let written = &bytes[place_of_over(&bytes, level)..];
            let said = over.map_or(vec![0], |Digest(digest)| [&[1], &digest[..]].concat());
            assert!(
                written.starts_with(&said),
                "{context}: {:?}",
                &written[..17]
            );
        }
        assert_eq!(CompactEncoding.decode_save(&bytes), Ok(save), "{context}");
    }
}

/// **A damaged digest of what a compact save was written over is refused**: a byte that says
/// neither that it is there nor that it is not, and a digest cut short.
#[test]
fn a_damaged_digest_of_what_a_save_was_written_over_is_refused() {
    let save = full_save();
    let bytes = CompactEncoding.encode_save(&save).expect("encodes");
    let at = place_of_over(&bytes, save.level.expect("it has one"));
    let Digest(digest) = save.over.expect("it has one");
    let written = [&[1], &digest[..]].concat();
    assert_eq!(bytes[at..at + 17], written, "a byte, then the digest");

    for byte in [2, 3, 0x7f, 0x80, 0xff] {
        let mut damaged = bytes.clone();
        damaged[at] = byte;
        let read = CompactEncoding.decode_save(&damaged);
        assert!(read.is_err(), "{byte} where it says if there is a digest");
    }
    for kept in 0..=digest.len() {
        let read = CompactEncoding.decode_save(&bytes[..at + 1 + kept]);
        assert!(
            read.is_err(),
            "a file that ends {kept} bytes into the digest"
        );
    }
}

/// Whatever a byte of a compact save becomes, reading it is an error or a
/// save, never a panic nor an allocation the file does not back.
#[test]
fn a_damaged_compact_save_never_panics() {
    let (level, save) = moved();
    let files = [(None, full_save()), (Some(&level), save)];
    for (level, save) in files {
        let bytes = CompactEncoding.encode_save(&save).expect("encodes");
        assert_eq!(CompactEncoding.decode_save(&bytes).as_ref(), Ok(&save));
        for cut in 0..bytes.len() {
            let read = CompactEncoding.decode_save(&bytes[..cut]);
            assert!(read.is_err(), "cut at {cut}, it reads");
        }
        let huge = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f];
        for at in 0..bytes.len() {
            for byte in [0, 1, 0x7f, 0x80, 0xff] {
                let mut damaged = bytes.clone();
                damaged[at] = byte;
                if let (Ok(read), Some(level)) = (CompactEncoding.decode_save(&damaged), level) {
                    let _ = load(level, &read);
                }
            }
            let mut damaged = bytes[..at].to_vec();
            damaged.extend(huge);
            damaged.extend(&bytes[at + 1..]);
            let _ = CompactEncoding.decode_save(&damaged);
        }
    }
}

/// How many times `name` is written in `bytes`.
fn times(name: &str, bytes: &[u8]) -> usize {
    bytes
        .windows(name.len())
        .filter(|window| *window == name.as_bytes())
        .count()
}

/// A compact save writes each name once, whichever of its parts use it and
/// however many imprints it links: a second table would write them all again.
#[test]
fn one_name_table_per_save() {
    let (component, structure, field) = ("Inventory", "KnapsackRecord", "rations");
    let value = || Record::Struct {
        name: structure.to_owned(),
        fields: vec![(field.to_owned(), text("three"))],
    };
    let sheet = || Sheet {
        traits: vec![
            column(component, &[], id(1), &text("before"), value()),
            column(component, &[field], id(2), &text("before"), value()),
        ],
        drawn: holding(id(7), component, value()),
        added: holding(id(3), component, value()),
        removed: vec![RemovedComponents {
            entity: id(4),
            components: vec![component.to_owned()],
        }],
        witnesses: holding(id(1), component, value()),
        ..Sheet::default()
    };
    let imprint = |root| ImprintRecord {
        root: id(root),
        stamp: AssetUUID::new(),
        sheet: sheet(),
    };
    let save = SaveRecord {
        level: Some(AssetUUID::new()),
        over: None,
        sheet: sheet(),
        imprints: vec![imprint(8), imprint(9)],
        outlines: Vec::new(),
    };
    let mut scene = holding(id(6), component, value());
    scene.imprints = save.imprints.clone();

    let saved = CompactEncoding.encode_save(&save).expect("encodes");
    let written = CompactEncoding.encode(&scene).expect("encodes");
    for name in [component, structure, field] {
        assert_eq!(times(name, &saved), 1, "`{name}` in a save");
        assert_eq!(times(name, &written), 1, "`{name}` in a scene");
    }
    assert_eq!(CompactEncoding.decode_save(&saved), Ok(save));
}
