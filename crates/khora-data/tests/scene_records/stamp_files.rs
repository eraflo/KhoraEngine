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

//! Records that link to stamps, written in every encoding and read back.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_data::ecs::Transform;
use khora_data::scene::{
    lay_stamp, read_scene_file, serialize_stamp, write_scene_file, ChildOrder, Digest,
    ImprintRecord, Placed, Redeclared, RemovedComponents, SaveRecord, Sheet,
};

use super::sheet_edits::column;
use super::stamp_sample::*;
use super::*;

/// A one-page record of `rows`, each holding a `Name`-like string.
fn named(rows: &[(PersistentId, &str)]) -> SceneRecord {
    SceneRecord {
        entities: rows.iter().map(|(id, _)| *id).collect(),
        pages: vec![PageRecord {
            components: vec!["Name".into()],
            rows: rows.iter().map(|(id, _)| *id).collect(),
            columns: vec![rows
                .iter()
                .map(|(_, name)| Record::Str((*name).into()).into())
                .collect()],
        }],
        imprints: Vec::new(),
        declared: Vec::new(),
    }
}

/// A scene with a plain entity and two imprints of two stamps, one left alone.
///
/// The other holds one difference of each kind. The values are strings, which
/// every encoding reads back as they were.
fn linking_scene() -> SceneRecord {
    let plain = PersistentId::authored(0x10);
    let (first, second) = (PersistentId::authored(0x20), PersistentId::authored(0x30));
    let (barrel, sight) = (PersistentId::authored(0x21), PersistentId::authored(0x22));
    let muzzle = PersistentId::authored(0x23);
    let changed = Sheet {
        traits: vec![column(
            "Name",
            &[],
            barrel,
            &Record::Str("Barrel".into()),
            Record::Str("Gun".into()),
        )],
        drawn: named(&[(muzzle, "Muzzle")]),
        added: named(&[(first, "Turret")]),
        removed: vec![RemovedComponents {
            entity: first,
            components: vec!["Light".into()],
        }],
        erased: vec![sight],
        orders: vec![ChildOrder {
            parent: Some(first),
            placed: vec![Placed {
                child: barrel,
                after: Some(plain),
                before: Some(sight),
            }],
        }],
        witnesses: named(&[(barrel, "Gun")]),
        declared: Vec::new(),
        redeclared: vec![Redeclared {
            component: "Motto".into(),
            below: Digest::of(&Record::Str("before".into())),
        }],
    };
    let mut scene = named(&[(plain, "Level")]);
    scene.imprints = vec![
        ImprintRecord {
            root: first,
            stamp: AssetUUID::new(),
            sheet: changed,
        },
        ImprintRecord {
            root: second,
            stamp: AssetUUID::new(),
            sheet: Sheet::default(),
        },
    ];
    scene
}

/// Every encoding keeps a record's stamp links: each imprint's root, its
/// stamp, and its differences of every kind. Through the scene file too,
/// header and all.
#[test]
fn every_encoding_keeps_a_records_stamp_links() {
    let scene = linking_scene();
    for (name, encoding) in every_encoding() {
        let back = through(&scene, name, encoding);
        assert_eq!(back.imprints, scene.imprints, "{name}: the links");
        assert_eq!(back, scene, "{name}: the record");

        let file = write_scene_file(&scene, encoding)
            .unwrap_or_else(|e| panic!("{name}: the file does not write: {e}"));
        let file = khora_core::scene::SceneFile::from_bytes(&file.to_bytes())
            .unwrap_or_else(|e| panic!("{name}: the file does not read: {e:?}"));
        let read = read_scene_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(read, scene, "{name}: through a file");
    }
}

/// A real scene with an imprint — captured, collapsed — opens the same
/// from every encoding as from the record itself.
#[test]
fn a_scene_with_an_imprint_opens_the_same_from_every_encoding() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 3.0;
    let scene = save(&world, &library);
    assert_eq!(scene.imprints.len(), 1);

    for (name, encoding) in every_encoding() {
        let back = through(&scene, name, encoding);
        assert_eq!(back.imprints.len(), 1, "{name}: the link is kept");
        let loaded = open(&back, &library);
        assert_same_world(&world, &loaded, name);
        let barrel = entity(&loaded, PersistentId::within(imprint, turret.barrel));
        assert_eq!(
            translation(&loaded, barrel),
            Vec3::new(3.0, 1.0, 0.0),
            "{name}"
        );
    }
}

/// A compact file says its layout in its first byte: 4, whatever it holds.
///
/// Any other is refused, never read as this one.
#[test]
fn a_compact_file_is_of_one_layout_and_no_other_is_read() {
    let mut world = World::new();
    super::declared_components::declare_both(&mut world);
    let entity = world.spawn(Transform::identity());
    let nothing = khora_core::script::ScriptValue::Unit;
    super::declared_components::attach(&mut world, entity, "Mood", nothing);
    let declaring = capture_world(&world).expect("captures");
    assert!(!declaring.declared.is_empty());

    let plain = named(&[(PersistentId::authored(0x10), "Level")]);
    for (what, record) in [
        ("a plain record", plain),
        ("a record with a script component", declaring),
        ("a record with imprints", linking_scene()),
    ] {
        let mut bytes = CompactEncoding.encode(&record).expect("encodes");
        assert_eq!(bytes.first(), Some(&4), "{what}: its layout");
        for other in [0, 1, 2, 3, 5, 0xff] {
            bytes[0] = other;
            assert!(
                CompactEncoding.decode(&bytes).is_err(),
                "{what}: read as layout {other}"
            );
        }
    }
}

/// The records a sheet holds cannot link to stamps: such a file is refused.
///
/// That keeps a file from nesting links inside links without end, each level a
/// deeper call when it is read. A game save lists its imprints beside its sheet.
#[test]
fn differences_that_link_to_stamps_are_refused_by_every_encoding() {
    let linking = linking_scene();
    let sheets = [
        (
            "drawn",
            Sheet {
                drawn: linking.clone(),
                ..Sheet::default()
            },
        ),
        (
            "added",
            Sheet {
                added: linking.clone(),
                ..Sheet::default()
            },
        ),
        (
            "witnesses",
            Sheet {
                witnesses: linking,
                ..Sheet::default()
            },
        ),
    ];
    for (name, encoding) in every_encoding() {
        for (what, sheet) in &sheets {
            let imprint = ImprintRecord {
                root: PersistentId::authored(0x50),
                stamp: AssetUUID::new(),
                sheet: sheet.clone(),
            };
            let mut scene = named(&[(PersistentId::authored(0x40), "Level")]);
            scene.imprints = vec![imprint.clone()];
            let written = encoding.encode(&scene);
            assert!(
                name != "compact" || written.is_err(),
                "an imprint whose `{what}` links to stamps is written without its links"
            );
            if let Ok(bytes) = written {
                assert!(
                    encoding.decode(&bytes).is_err(),
                    "{name}: an imprint whose `{what}` links to stamps reads"
                );
            }
            let saves = [
                (sheet.clone(), Vec::new()),
                (Sheet::default(), vec![imprint]),
            ];
            for (sheet, imprints) in saves {
                let save = SaveRecord {
                    level: Some(AssetUUID::new()),
                    over: None,
                    sheet,
                    imprints,
                    outlines: Vec::new(),
                };
                let written = encoding.encode_save(&save);
                assert!(
                    name != "compact" || written.is_err(),
                    "a save whose `{what}` links to stamps is written without its links"
                );
                if let Ok(bytes) = written {
                    assert!(
                        encoding.decode_save(&bytes).is_err(),
                        "{name}: a save whose `{what}` links to stamps reads"
                    );
                }
            }
        }
    }
}

/// A tower imprint saved over the file of the turret it holds — the tower
/// stamp contains the turret, so the turret file would contain itself
/// through it — is written whole. The turret file then spawns the tower's
/// content; the tower stamp, which links to the turret, still spawns; and
/// a scene holding the tower saves and opens again.
#[test]
fn a_stamp_written_with_an_imprint_that_contains_it_stays_loadable() {
    let turret = turret();
    let turret_stamp = AssetUUID::new();
    let tower_stamp = AssetUUID::new();
    let library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    let library = library.with(tower_stamp, tower.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, tower_stamp, &library).expect("instantiates");

    let bytes = serialize_stamp(&world, root, turret_stamp, &library).expect("writes");
    let file = khora_core::scene::SceneFile::from_bytes(&bytes).expect("a scene file");
    let written = read_scene_file(&file).expect("reads");
    assert!(written.imprints.is_empty(), "{:?}", written.imprints);
    let library = library.with(turret_stamp, written);

    let mut spawned = World::new();
    lay_stamp(&mut spawned, turret_stamp, &library).expect("the turret file spawns");
    assert_eq!(
        spawned.iter_entities().count(),
        4,
        "the tower's four entities"
    );
    let mut towers = World::new();
    lay_stamp(&mut towers, tower_stamp, &library).expect("the tower spawns");
    assert_eq!(towers.iter_entities().count(), 1 + 4);
    let scene = save(&towers, &library);
    let loaded = open(&scene, &library);
    assert_same_world(&towers, &loaded, "tower over turret");
}
