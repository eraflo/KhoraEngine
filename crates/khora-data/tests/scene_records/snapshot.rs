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

//! A world through a snapshot and back: every component, every identity,
//! every reference.

use khora_core::asset::{AssetUUID, Material};
use khora_core::math::{Vec2, Vec3};
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::scene::{SceneFile, SCENE_FORMAT_VERSION};
use khora_core::script::ScriptValue;
use khora_data::ecs::{AssetRef, FieldKind, Name, Parent, Transform};
use khora_data::scene::record::ReportKind;
use khora_data::scene::snapshot::{prepare_snapshot, write_snapshot, SNAPSHOT_ENCODING_ID};
use khora_data::scene::LoadFailure;
use khora_data::ui::UiImage;

use super::asset_ref_fields::{Outfit, Palette};
use super::declared_components::assert_same_rows;
use super::declared_components::{
    attach, declare_behavior, entity_field, field, field_of, with_fields, NO_ONE,
};
use super::renames::{Beacon, Stamina};
use super::round_trip::SUPERSEDED;
use super::sample::{sample_world, GUARD};
use super::sheet_reading::{Engine, Ledger, Vessel};
use super::stamp_apply_session_only::Rigging;
use super::*;

/// `world` written as a snapshot, then read back as a file on disk would be.
pub fn snapshot_of(world: &World) -> SceneFile {
    let file = write_snapshot(world, &khora_data::scene::NoStamps)
        .unwrap_or_else(|e| panic!("the snapshot failed: {e}"));
    SceneFile::from_bytes(&file.to_bytes()).expect("a snapshot file parses")
}

/// The encoding a file's header names.
pub fn encoding_of(file: &SceneFile) -> String {
    String::from_utf8_lossy(&file.header.encoding_id)
        .trim_end_matches('\0')
        .to_owned()
}

/// Brings the snapshot `file` into `world` under its saved identities.
pub fn load_snapshot(world: &mut World, file: &SceneFile) -> Result<Applied, LoadFailure> {
    let prepared = prepare_snapshot(world, file.clone())?;
    Ok(prepared.commit(world, Identity::Keep))
}

/// Declares the behavior `Holder`: the entity fields `entities`, and
/// `crowd` and `aim`, any value.
fn declare_holder(world: &mut World, entities: &[&str]) {
    let mut fields: Vec<_> = entities
        .iter()
        .map(|entity| field(entity, FieldKind::Entity, ScriptValue::Entity(NO_ONE)))
        .collect();
    fields.push(field(
        "crowd",
        FieldKind::Value,
        ScriptValue::Array(Vec::new()),
    ));
    fields.push(field("aim", FieldKind::Value, ScriptValue::Null));
    declare_behavior(world, "Holder", "ai/holder.erg", fields);
}

/// A snapshot holds every component a scene records — the sample's, its
/// declared behavior included, and the test's own — and brings all of them
/// back equal, each entity under the identity it had, with nothing adapted:
/// a snapshot is read by the schema that wrote it.
#[test]
fn a_snapshot_round_trips_every_registration() {
    let (mut src, sample) = sample_world();
    src.spawn((
        Beacon { range: 42.5 },
        Stamina {
            reserve: 7.5,
            regen: 0.25,
        },
    ));
    src.spawn(Outfit::default());
    src.spawn(Palette::default());
    src.spawn(Rigging::default());
    src.spawn(Ledger::default());
    // One per variant: `Boiler` has an older name, and `Oars` comes after it.
    let boiler = Engine::Boiler {
        pressure: 3.0,
        fuel: 4.0,
    };
    for engine in [Engine::Idle, boiler, Engine::Oars(6)] {
        src.spawn(Vessel {
            engine,
            ..Vessel::default()
        });
    }
    for reg in saved_registrations().filter(|reg| !SUPERSEDED.contains(&reg.type_name)) {
        assert!(
            src.iter_entities()
                .any(|entity| (reg.to_json)(&src, entity).is_some()),
            "the world carries no `{}`",
            reg.type_name
        );
    }
    for entity in [sample.root, sample.child, sample.panel] {
        src.mark_authored(entity).expect("authored");
    }

    let file = snapshot_of(&src);
    assert_eq!(encoding_of(&file), SNAPSHOT_ENCODING_ID);
    assert_eq!(encoding_of(&file), "KH_SNAPSHOT_V1");
    assert_eq!(file.header.format_version, SCENE_FORMAT_VERSION);

    let mut dst = World::new();
    let applied =
        load_snapshot(&mut dst, &file).unwrap_or_else(|e| panic!("the snapshot did not load: {e}"));
    assert!(
        applied.report.is_clean(),
        "a snapshot adapted something: {:?}",
        applied.report.entries
    );
    assert_eq!(applied.entities.len(), src.iter_entities().count());
    for (id, entity) in &applied.entities {
        assert_eq!(dst.persistent_id(*entity), Some(*id));
    }
    assert_same_world(&src, &dst, "snapshot");
    assert_same_rows(&src, &dst, &[GUARD], "snapshot");
}

/// A snapshot writes values by position: the names of a component's fields
/// are not in it.
#[test]
fn a_snapshot_holds_no_field_names() {
    let (src, _) = sample_world();
    let file = snapshot_of(&src);
    for field in [
        b"translation".as_slice(),
        b"flex_direction",
        b"initial_velocity",
    ] {
        assert!(
            !file
                .payload
                .windows(field.len())
                .any(|window| window == field),
            "the field name `{}` is in the snapshot",
            String::from_utf8_lossy(field)
        );
    }
}

/// Identities and references survive a snapshot: authored and created ids,
/// entity references in a behavior's field and in a list,
/// asset references, and the hierarchy with its children in their order —
/// loaded beside entities the world already has.
#[test]
fn a_snapshot_keeps_identities_and_references() {
    let mut src = World::new();
    declare_holder(&mut src, &["target"]);
    // Ids a fresh world would not hand out in this order.
    let scratch: Vec<_> = (0..4).map(|_| src.spawn(Transform::identity())).collect();
    for entity in scratch {
        src.despawn(entity);
    }
    let root = src.spawn((Transform::identity(), Name::new("Root")));
    let third = src.spawn((Transform::identity(), Name::new("Third")));
    let first = src.spawn((Transform::identity(), Name::new("First")));
    let second = src.spawn((
        Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        Name::new("Second"),
        AssetRef::<Mesh>::Asset(AssetUUID::new_v5("meshes/rock.gltf")),
        AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new_v5("materials/rock.kmat")),
    ));
    let panel = src.spawn(UiImage {
        texture: Some(AssetRef::Asset(AssetUUID::new_v5("textures/wall.png"))),
    });
    for child in [first, second, third] {
        src.set_parent(child, Some(root));
    }
    let holder = src.spawn((Transform::identity(), Name::new("Holder")));
    attach(
        &mut src,
        holder,
        "Holder",
        with_fields(&[
            ("target", ScriptValue::Entity(second)),
            (
                "crowd",
                ScriptValue::Array(vec![ScriptValue::Entity(third), ScriptValue::Entity(root)]),
            ),
            ("aim", ScriptValue::Vec2(Vec2::new(1.0, -2.0))),
        ]),
    );
    src.set_parent(holder, Some(first));
    for entity in [root, first, holder] {
        src.mark_authored(entity).expect("authored");
    }

    let file = snapshot_of(&src);

    let mut dst = World::new();
    // An authored resident: its identity cannot be one of the created ids
    // the snapshot numbers its never-identified entities with, so every
    // loaded entity keeps the identity it was saved under.
    let resident = dst.spawn((Transform::identity(), Name::new("Resident")));
    let resident_id = dst.mark_authored(resident).expect("authored");
    load_snapshot(&mut dst, &file).unwrap_or_else(|e| panic!("the snapshot did not load: {e}"));

    let twin = |entity: EntityId| {
        let id = src.persistent_id(entity).expect("a live entity has an id");
        dst.entity_with_id(id)
            .unwrap_or_else(|| panic!("nothing in the loaded world is {id:?}"))
    };
    assert_eq!(dst.persistent_id(resident), Some(resident_id));
    assert_eq!(
        dst.get::<Name>(resident).map(Name::as_str),
        Some("Resident")
    );
    assert_eq!(dst.iter_entities().count(), src.iter_entities().count() + 1);

    // The hierarchy, siblings in the order the scene had them.
    let children = dst
        .get::<Children>(twin(root))
        .expect("the root has children");
    assert_eq!(
        children.0,
        vec![twin(first), twin(second), twin(third)],
        "children keep their order"
    );
    for child in [first, second, third] {
        assert_eq!(dst.get::<Parent>(twin(child)), Some(&Parent(twin(root))));
    }
    assert_eq!(dst.get::<Parent>(twin(holder)), Some(&Parent(twin(first))));

    // Entity references, wherever they sit.
    assert_eq!(
        entity_field(&dst, twin(holder), "Holder", "target"),
        twin(second)
    );
    assert_eq!(
        field_of(&dst, twin(holder), "Holder", "crowd"),
        Some(ScriptValue::Array(vec![
            ScriptValue::Entity(twin(third)),
            ScriptValue::Entity(twin(root)),
        ]))
    );
    assert_eq!(
        field_of(&dst, twin(holder), "Holder", "aim"),
        Some(ScriptValue::Vec2(Vec2::new(1.0, -2.0)))
    );

    // Asset references, verbatim.
    assert_eq!(
        dst.get::<AssetRef<Mesh>>(twin(second)),
        Some(&AssetRef::<Mesh>::Asset(AssetUUID::new_v5(
            "meshes/rock.gltf"
        )))
    );
    assert!(
        matches!(
            dst.get::<AssetRef<Box<dyn Material>>>(twin(second)),
            Some(AssetRef::<Box<dyn Material>>::Asset(uuid)) if *uuid == AssetUUID::new_v5("materials/rock.kmat")
        ),
        "the material asset reference is kept"
    );
    assert_eq!(
        dst.get::<UiImage>(twin(panel))
            .map(|image| image.texture.clone()),
        Some(Some(AssetRef::Asset(AssetUUID::new_v5(
            "textures/wall.png"
        ))))
    );

    // Identities of both kinds, and a later spawn does not take one of them.
    for entity in [root, first, second, third, holder, panel] {
        assert_eq!(dst.persistent_id(twin(entity)), src.persistent_id(entity));
    }
    let later = dst.spawn(Transform::identity());
    let later_id = dst.persistent_id(later).expect("id");
    for entity in src.iter_entities() {
        assert_ne!(
            Some(later_id),
            src.persistent_id(entity),
            "a spawn after the load reuses a loaded identity"
        );
    }
}

/// A reference to an entity the snapshot does not hold names the world's
/// one nowhere entity — the same one a record load binds such a reference
/// to — and is reported.
#[test]
fn a_dead_reference_in_a_snapshot_names_the_nowhere_entity() {
    let mut src = World::new();
    declare_holder(&mut src, &["first", "second"]);
    let gone_one = src.spawn((Transform::identity(), Name::new("GoneOne")));
    let gone_two = src.spawn((Transform::identity(), Name::new("GoneTwo")));
    let holder = src.spawn((Transform::identity(), Name::new("Holder")));
    attach(
        &mut src,
        holder,
        "Holder",
        with_fields(&[
            ("first", ScriptValue::Entity(gone_one)),
            ("second", ScriptValue::Entity(gone_two)),
        ]),
    );
    let holder_id = src.persistent_id(holder).expect("id");
    src.despawn(gone_one);
    src.despawn(gone_two);

    let file = snapshot_of(&src);
    let mut dst = World::new();
    let applied =
        load_snapshot(&mut dst, &file).unwrap_or_else(|e| panic!("a dead reference loads: {e}"));
    let fields = |world: &World, entity: EntityId| {
        ["first", "second"].map(|name| entity_field(world, entity, "Holder", name))
    };
    let holder_back = dst.entity_with_id(holder_id).expect("the holder loaded");
    let [first, second] = fields(&dst, holder_back);
    assert_eq!(first, second, "two missing entities, one nowhere entity");
    let nowhere = first;
    assert!(!dst.contains(nowhere), "nowhere is not alive");
    assert_eq!(dst.persistent_id(nowhere), None, "nowhere has no identity");

    let dead: Vec<_> = applied
        .report
        .entries
        .iter()
        .filter(|entry| entry.kind == ReportKind::DeadReference)
        .collect();
    assert!(!dead.is_empty(), "dead references are reported");
    for entry in dead {
        assert_eq!(entry.entity, Some(holder_id), "{entry:?}");
        assert_eq!(entry.component.as_deref(), Some("Holder"), "{entry:?}");
    }

    // The record path, into the same world, binds to the same entity.
    let record = capture_world(&src).expect("captures");
    dst.despawn(holder_back);
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");
    let &(_, holder_again) = applied
        .entities
        .iter()
        .find(|(id, _)| *id == holder_id)
        .expect("the holder loaded");
    assert_eq!(fields(&dst, holder_again), [nowhere; 2]);

    // And a second snapshot load reuses it too.
    dst.despawn(holder_again);
    load_snapshot(&mut dst, &file).expect("loads again");
    let holder_third = dst.entity_with_id(holder_id).expect("the holder loaded");
    assert_eq!(fields(&dst, holder_third), [nowhere; 2]);
    assert!(!dst.contains(nowhere));
}

/// **Restoring a snapshot again and again reuses the slots the previous
/// restore freed** — the editor's Play then Stop, each Stop replacing the
/// played world with the snapshot taken at Play: the old entities despawn as
/// the snapshot's arrive, and the next restore takes their slots rather than
/// growing the store by a world's worth each time.
#[test]
fn restoring_a_snapshot_repeatedly_reuses_the_freed_slots() {
    let mut world = World::new();
    for i in 0..32 {
        world.spawn((Transform::identity(), Name::new(format!("e{i}"))));
    }
    let file = snapshot_of(&world);
    let mut highest = 0;
    for round in 0..20 {
        let prepared = prepare_snapshot(&mut world, file.clone())
            .unwrap_or_else(|e| panic!("round {round}: the snapshot prepares: {e}"));
        let old: Vec<EntityId> = world.iter_entities().collect();
        for entity in old {
            assert!(world.despawn(entity));
        }
        let applied = prepared.commit(&mut world, Identity::Keep);
        highest = applied
            .entities
            .iter()
            .map(|(_, entity)| entity.index)
            .fold(highest, u32::max);
    }
    assert!(
        highest < 3 * 32,
        "twenty restores of 32 entities reached index {highest}: each grew the store"
    );
}

/// A snapshot is read back in the session that wrote it, where the asset
/// store still holds a mesh made in code: the entity keeps its reference to
/// that mesh, under the same uuid.
#[test]
fn a_mesh_made_in_code_survives_a_snapshot_round_trip() {
    let mut src = World::new();
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    let entity = src.spawn((Transform::identity(), made.clone()));
    let id = src.mark_authored(entity).expect("authored");

    let file = snapshot_of(&src);
    let mut dst = World::new();
    let applied =
        load_snapshot(&mut dst, &file).unwrap_or_else(|e| panic!("the snapshot did not load: {e}"));

    assert!(
        applied.report.is_clean(),
        "a snapshot adapted the mesh made in code: {:?}",
        applied.report.entries
    );
    let restored = dst.entity_with_id(id).expect("the entity is restored");
    assert_eq!(
        dst.get::<AssetRef<Mesh>>(restored),
        Some(&made),
        "the restored entity lost its mesh made in code"
    );
}
