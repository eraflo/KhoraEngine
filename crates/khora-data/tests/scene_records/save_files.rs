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

//! Game saves as files.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, HEADER_MAGIC_BYTES, SAVE_MAGIC_BYTES};
use khora_data::ecs::{Light, Name, Transform};
use khora_data::scene::{
    capture_save, compose, prepare_game, read_save_file, read_scene_file, write_save_file,
    write_scene_file, NoStamps, SaveRecord, SceneFileReadError,
};

use super::declared_components::{assert_same_rows, state_of};
use super::sample::{sample_world, GUARD};
use super::sheet_edits::wholes;
use super::*;

/// The sample world as a scene, then played: one entity moved, one
/// destroyed, one spawned, and a behavior caught mid-sequence. The world as
/// played, the base scene, and the save.
fn played_sample() -> (World, SceneRecord, SaveRecord) {
    let (mut world, sample) = sample_world();
    for entity in [
        sample.root,
        sample.child,
        sample.grandchild,
        sample.body,
        sample.guard,
        sample.panel,
    ] {
        world.mark_authored(entity).expect("authored");
    }
    let base = capture_world(&world).expect("the base captures");

    world
        .get_mut::<Transform>(sample.root)
        .expect("placed")
        .translation = Vec3::new(4.0, 5.0, 6.0);
    world.despawn(sample.panel);
    let spawned = world.spawn((
        Transform::from_translation(Vec3::new(0.5, 0.0, 0.0)),
        Name::new("Spawned"),
    ));
    world
        .add_component(spawned, Light::point())
        .expect("a light attaches");

    let save = capture_save(
        &world,
        AssetUUID::new_v5("scenes/sample.kscene"),
        &base,
        &NoStamps,
    )
    .expect("the save captures");
    (world, base, save)
}

/// **Every encoding carries a save**: read back, it composes the world that was saved.
///
/// Its level, its differences value by value, its tombstones, and its whole
/// components, one of them a state frozen mid-sequence with an entity in a
/// register.
#[test]
fn every_encoding_round_trips_a_save_record() {
    let (played, base, save) = played_sample();
    assert!(!save.sheet.erased.is_empty(), "the sample destroys one");
    assert!(!save.sheet.traits.is_empty(), "the sample moves one");
    assert!(!save.sheet.drawn.entities.is_empty(), "and makes one");
    assert!(
        save.sheet
            .added
            .pages
            .iter()
            .any(|page| page.components.contains(&state_of(GUARD))),
        "the sample's observed state is in the save"
    );

    for (name, encoding) in every_encoding() {
        let file = write_save_file(&save, encoding)
            .unwrap_or_else(|e| panic!("{name}: the save does not encode: {e}"));
        assert_eq!(file.header.magic_bytes, SAVE_MAGIC_BYTES, "{name}");
        let file = SceneFile::from_bytes(&file.to_bytes())
            .unwrap_or_else(|e| panic!("{name}: the save file does not parse: {e:?}"));
        let back = read_save_file(&file)
            .unwrap_or_else(|e| panic!("{name}: the save does not decode: {e:?}"));

        assert_eq!(back.level, save.level, "{name}: the level");
        let (read, written) = (&back.sheet, &save.sheet);
        assert_eq!(read.erased, written.erased, "{name}: the tombstones");
        assert_eq!(read.removed, written.removed, "{name}: the removals");
        assert_eq!(read.orders, written.orders, "{name}: the places");
        assert_eq!(read.traits.len(), written.traits.len(), "{name}");
        for (read, written) in read.traits.iter().zip(&written.traits) {
            assert_eq!(read.component, written.component, "{name}");
            assert_eq!(read.path, written.path, "{name}: a value's place");
            assert_eq!(read.rows, written.rows, "{name}: a value's entities");
            assert_eq!(read.below, written.below, "{name}: the digests");
        }
        for (read, written) in wholes(read).into_iter().zip(wholes(written)) {
            assert_eq!(read.entities, written.entities, "{name}: the entities");
            assert_eq!(read.pages.len(), written.pages.len(), "{name}: the pages");
            for (page, expected) in read.pages.iter().zip(&written.pages) {
                assert_eq!(page.components, expected.components, "{name}: a signature");
                assert_eq!(page.rows, expected.rows, "{name}: a page's rows");
            }
        }
        if name == "compact" {
            assert_eq!(back, save, "compact keeps every record exactly");
        }

        let mut dst = World::new();
        let prepared = compose(&base, &back, &NoStamps)
            .and_then(|record| prepare_game(&mut dst, &record))
            .unwrap_or_else(|e| panic!("{name}: the game does not load: {e}"));
        let applied = prepared.commit(&mut dst, Identity::Keep);
        assert!(
            applied.report.is_clean(),
            "{name}: a same-build round trip adapted something: {:?}",
            applied.report
        );
        assert_same_world(&played, &dst, name);
        assert_same_rows(&played, &dst, &[GUARD, &state_of(GUARD)], name);
    }
}

/// **A save is not a scene.** Each file says what it is in its header, and a
/// reader refuses the other kind rather than misread it: opening a save as a
/// level, or loading a level as a save, is an error naming the mistake.
#[test]
fn a_save_file_is_refused_as_a_scene_and_a_scene_as_a_save() {
    let (_, base, save) = played_sample();
    for (name, encoding) in every_encoding() {
        let save_file = write_save_file(&save, encoding).expect("the save encodes");
        let scene_file = write_scene_file(&base, encoding).expect("the scene encodes");
        assert_eq!(save_file.header.magic_bytes, SAVE_MAGIC_BYTES, "{name}");
        assert_eq!(scene_file.header.magic_bytes, HEADER_MAGIC_BYTES, "{name}");

        assert_eq!(
            read_scene_file(&save_file),
            Err(SceneFileReadError::NotAScene),
            "{name}: a save read as a scene"
        );
        assert_eq!(
            read_save_file(&scene_file),
            Err(SceneFileReadError::NotASave),
            "{name}: a scene read as a save"
        );
    }
}
