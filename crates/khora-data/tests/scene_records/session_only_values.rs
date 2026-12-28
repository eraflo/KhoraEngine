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

//! Values only the session holds (a mesh made in code): a stamp file leaves
//! them out and says so, and a file holding one anyway is refused it.

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_data::ecs::{AssetRef, Name, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{serialize_stamp_reporting, serialize_subtree_reporting, NoStamps};

use super::sheet_edits::{names_in, trait_mut};
use super::*;

/// The `NotSaved` entry a save gives for `entity`'s mesh made in code.
fn mesh_left_out(entity: PersistentId) -> ReportEntry {
    ReportEntry {
        entity: Some(entity),
        component: Some("AssetRef<Mesh>".to_owned()),
        path: String::new(),
        kind: ReportKind::NotSaved,
    }
}

/// `record` with the `AssetRef<Mesh>` of the entity known as `id` rewritten to name a
/// mesh made in code, as no save writes it.
fn forge_made(record: &mut SceneRecord, id: PersistentId) {
    name_made(value_mut(record, id, "AssetRef<Mesh>"));
}

/// Rewrites the mesh reference `reference` to name a mesh made in code.
fn name_made(reference: &mut Record) {
    match reference {
        Record::Variant { variant, .. } => *variant = "Made".to_owned(),
        other => panic!("a mesh reference is recorded as a variant, got {other:?}"),
    }
}

/// A crate stamp: a root and one member drawn with an authored mesh, by its
/// ids in the stamp.
struct Crate {
    record: SceneRecord,
    member: PersistentId,
    mesh: AssetRef<Mesh>,
}

/// Returns the crate stamp, captured from a world of its own.
fn crate_stamp() -> Crate {
    let mut world = World::new();
    let mesh = AssetRef::<Mesh>::Asset(AssetUUID::new());
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    let member = world.spawn((Transform::identity(), Name::new("Lid"), mesh.clone()));
    world.set_parent(member, Some(root));
    world.mark_authored(root).expect("authored");
    let member = world.mark_authored(member).expect("authored");
    Crate {
        record: khora_data::scene::capture_subtree(&world, root).expect("the crate captures"),
        member,
        mesh,
    }
}

/// A level holding an imprint of `stamp`, the imprint's lid given a mesh
/// made in code: the world, the level, the lid and the mesh it was given.
fn level_with_made_lid(
    lid: PersistentId,
    stamp: AssetUUID,
    library: &dyn khora_data::scene::StampSource,
) -> (World, EntityId, EntityId, AssetRef<Mesh>) {
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    world.mark_authored(level).expect("authored");
    let root =
        khora_data::scene::lay_stamp(&mut world, stamp, library).expect("the crate instantiates");
    world.set_parent(root, Some(level));
    let imprint = world.persistent_id(root).expect("an id");
    let lid = world
        .entity_with_id(PersistentId::within(imprint, lid))
        .expect("the imprint's lid");
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    assert!(
        world.set_component(lid, made.clone()),
        "the lid is remeshed"
    );
    (world, level, lid, made)
}

/// A stamp file written from a subtree holding a mesh made in code leaves the
/// mesh out and reports it, whether it is written as a stamp or a copy.
#[test]
fn a_stamp_file_reports_the_mesh_made_in_code_it_leaves_out() {
    let mut world = World::new();
    let root = world.spawn((
        Transform::identity(),
        Name::new("Made"),
        AssetRef::<Mesh>::Made(AssetUUID::new()),
    ));
    let id = world.mark_authored(root).expect("authored");

    let (_, as_stamp) = serialize_stamp_reporting(&world, root, AssetUUID::new(), &NoStamps)
        .expect("the stamp is written");
    let (_, as_copy) =
        serialize_subtree_reporting(&world, root, &NoStamps).expect("the subtree is written");

    assert_eq!(as_stamp, [mesh_left_out(id)], "written as a stamp");
    assert_eq!(as_copy, [mesh_left_out(id)], "written as a copy");
}

/// A mesh made in code written into a scene record (by hand: no save writes
/// one) names nothing a load can find. The load drops it from its entity and
/// reports it `Dropped`; the entity keeps its other components, and its page
/// neighbour keeps its own mesh.
#[test]
fn a_mesh_made_in_code_written_into_a_record_is_dropped_and_reported() {
    let mut src = World::new();
    let authored_mesh = AssetRef::<Mesh>::Asset(AssetUUID::new());
    let kept = src.spawn((
        Transform::identity(),
        Name::new("Kept"),
        authored_mesh.clone(),
    ));
    let forged = src.spawn((
        Transform::identity(),
        Name::new("Forged"),
        AssetRef::<Mesh>::Asset(AssetUUID::new()),
    ));
    let kept_id = src.mark_authored(kept).expect("authored");
    let forged_id = src.mark_authored(forged).expect("authored");
    let mut record = capture_world(&src).expect("captures");
    match value_mut(&mut record, forged_id, "AssetRef<Mesh>") {
        Record::Variant { variant, .. } => *variant = "Made".to_owned(),
        other => panic!("a mesh reference is recorded as a variant, got {other:?}"),
    }

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    let forged = dst
        .entity_with_id(forged_id)
        .expect("the forged entity loads");
    let kept = dst.entity_with_id(kept_id).expect("the kept entity loads");
    assert_eq!(
        dst.get::<AssetRef<Mesh>>(forged),
        None,
        "the load kept a mesh made in code read from a file"
    );
    assert_eq!(
        dst.get::<Name>(forged).map(Name::as_str),
        Some("Forged"),
        "the entity lost its other components"
    );
    assert_eq!(
        dst.get::<AssetRef<Mesh>>(kept),
        Some(&authored_mesh),
        "its page neighbour lost its mesh"
    );
    assert!(
        applied.report.entries.contains(&ReportEntry {
            entity: Some(forged_id),
            component: Some("AssetRef<Mesh>".to_owned()),
            path: String::new(),
            kind: ReportKind::Dropped,
        }),
        "the load does not report the mesh it refused: {:?}",
        applied.report.entries
    );
}

/// A game save leaves out a mesh made in code given during play, and reports
/// it `NotSaved` on its entity.
#[test]
fn capture_save_reporting_reports_a_mesh_made_in_code_left_out() {
    let mut world = World::new();
    let hero = world.spawn((Transform::identity(), Name::new("Hero")));
    let hero_id = world.mark_authored(hero).expect("authored");
    let base = capture_world(&world).expect("the scene captures");
    world
        .add_component(hero, AssetRef::<Mesh>::Made(AssetUUID::new()))
        .expect("the hero takes a mesh");

    let (save, left_out) =
        khora_data::scene::capture_save_reporting(&world, AssetUUID::new(), &base, &NoStamps)
            .expect("the game captures");

    assert!(
        !names_in(&save.sheet).contains("AssetRef<Mesh>"),
        "the game save names the mesh made in code"
    );
    assert_eq!(left_out, [mesh_left_out(hero_id)]);
}

/// **A copy within the session keeps what only the session holds.** Copying a
/// subtree holding a mesh made in code gives a copy naming the same mesh, and
/// the copy reports nothing.
#[test]
fn copying_a_subtree_keeps_its_mesh_made_in_code() {
    let mut world = World::new();
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    let root = world.spawn((Transform::identity(), Name::new("Made"), made.clone()));
    world.mark_authored(root).expect("authored");

    let (copy, report) =
        khora_data::scene::copy_subtree(&mut world, root, &NoStamps).expect("the subtree copies");

    assert_ne!(copy, root, "the copy is another entity");
    assert_eq!(
        world.get::<AssetRef<Mesh>>(copy),
        Some(&made),
        "the copy lost the mesh made in code"
    );
    assert!(report.is_clean(), "the copy reported {:?}", report.entries);
}

/// An entity whose only component is a mesh made in code, read from a file,
/// still loads, under its identity and with no component, the mesh reported
/// `Dropped`.
#[test]
fn an_entity_holding_only_a_mesh_made_in_code_loads_bare() {
    let mut src = World::new();
    let only = src.spawn(AssetRef::<Mesh>::Asset(AssetUUID::new()));
    let id = src.mark_authored(only).expect("authored");
    let mut record = capture_world(&src).expect("captures");
    forge_made(&mut record, id);

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    let loaded = dst
        .entity_with_id(id)
        .expect("the entity holding only a mesh made in code is not loaded");
    assert_eq!(dst.get::<AssetRef<Mesh>>(loaded), None);
    assert_eq!(dst.iter_entities().count(), 1, "one entity loads");
    assert!(
        applied
            .report
            .entries
            .iter()
            .any(|entry| entry.entity == Some(id) && entry.kind == ReportKind::Dropped),
        "the load does not report the mesh it refused: {:?}",
        applied.report.entries
    );
}

/// A scene saved from an entity whose only component is a mesh made in code
/// keeps the entity, and a load of it gives the entity back, bare.
#[test]
fn an_entity_holding_only_a_mesh_made_in_code_is_saved_and_loads_bare() {
    let mut src = World::new();
    let only = src.spawn(AssetRef::<Mesh>::Made(AssetUUID::new()));
    let id = src.mark_authored(only).expect("authored");

    let record = capture_world(&src).expect("captures");
    let mut dst = World::new();
    apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    assert!(record.entities.contains(&id), "the entity is not recorded");
    assert!(
        dst.entity_with_id(id).is_some(),
        "the entity saved without its mesh made in code does not load"
    );
}

/// A page whose middle row names a mesh made in code loads its neighbours as
/// written: each entity under its identity, under its parent, the parent's
/// children in their saved order, and the refused row keeps its parent.
#[test]
fn a_refused_mesh_leaves_its_page_neighbours_ids_parents_and_order() {
    let mut src = World::new();
    let parent = src.spawn((Transform::identity(), Name::new("Parent")));
    let meshes: Vec<AssetRef<Mesh>> = (0..3)
        .map(|_| AssetRef::<Mesh>::Asset(AssetUUID::new()))
        .collect();
    let children: Vec<EntityId> = meshes
        .iter()
        .enumerate()
        .map(|(n, mesh)| {
            let child = src.spawn((
                Transform::identity(),
                Name::new(format!("Child {n}")),
                mesh.clone(),
            ));
            src.set_parent(child, Some(parent));
            child
        })
        .collect();
    src.mark_authored(parent).expect("authored");
    let ids: Vec<PersistentId> = children
        .iter()
        .map(|child| src.mark_authored(*child).expect("authored"))
        .collect();
    let mut record = capture_world(&src).expect("captures");
    forge_made(&mut record, ids[1]);

    let mut dst = World::new();
    apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    let parent = dst
        .entity_with_id(src.persistent_id(parent).expect("an id"))
        .expect("the parent loads");
    let loaded: Vec<EntityId> = ids
        .iter()
        .map(|id| dst.entity_with_id(*id).expect("each child loads"))
        .collect();
    for (n, child) in loaded.iter().enumerate() {
        assert_eq!(
            dst.get::<Name>(*child).map(Name::as_str),
            Some(format!("Child {n}").as_str()),
            "child {n} took another's values"
        );
        assert_eq!(
            dst.get::<khora_data::ecs::Parent>(*child).map(|p| p.0),
            Some(parent),
            "child {n} lost its parent"
        );
    }
    assert_eq!(dst.get::<AssetRef<Mesh>>(loaded[0]), Some(&meshes[0]));
    assert_eq!(dst.get::<AssetRef<Mesh>>(loaded[1]), None);
    assert_eq!(dst.get::<AssetRef<Mesh>>(loaded[2]), Some(&meshes[2]));
    assert_eq!(
        dst.get::<Children>(parent).map(|c| c.0.clone()),
        Some(loaded),
        "the parent's children are not in their saved order"
    );
}

/// A level's mesh, replaced during play by one made in code, is back at the load.
///
/// The save says it left the made one out, names no mesh, and holds the
/// entity's other changes; a mesh the level was given since is the one loaded.
#[test]
fn a_mesh_made_in_code_gives_the_level_its_own_back() {
    let mut world = World::new();
    let authored = AssetRef::<Mesh>::Asset(AssetUUID::new());
    let hero = world.spawn((Transform::identity(), Name::new("Hero"), authored.clone()));
    let hero_id = world.mark_authored(hero).expect("authored");
    let base = capture_world(&world).expect("the scene captures");
    let since = AssetRef::<Mesh>::Asset(AssetUUID::new());
    assert!(world.set_component(hero, since.clone()));
    let patched = capture_world(&world).expect("the scene captures");
    assert!(
        world.set_component(hero, AssetRef::<Mesh>::Made(AssetUUID::new())),
        "the hero's mesh is replaced"
    );
    world.get_mut::<Name>(hero).expect("named").0 = "Hero, played".into();

    let (save, left_out) =
        khora_data::scene::capture_save_reporting(&world, AssetUUID::new(), &base, &NoStamps)
            .expect("the game captures");
    assert_eq!(left_out, [mesh_left_out(hero_id)]);
    assert!(
        !names_in(&save.sheet).contains("AssetRef<Mesh>"),
        "the save names a mesh: {:?}",
        save.sheet
    );

    for (level, mesh) in [(&base, &authored), (&patched, &since)] {
        let (composed, report) = khora_data::scene::compose_reporting(level, &save, &NoStamps)
            .expect("the game composes");
        assert_eq!(report, [], "nothing to say of it at the load");
        let mut loaded = World::new();
        khora_data::scene::prepare_game(&mut loaded, composed)
            .expect("the game prepares")
            .commit(&mut loaded, Identity::Keep);
        let hero = loaded.entity_with_id(hero_id).expect("the hero loads");
        assert_eq!(
            loaded.get::<Name>(hero).map(Name::as_str),
            Some("Hero, played"),
            "the hero's other change is lost"
        );
        assert_eq!(loaded.get::<AssetRef<Mesh>>(hero), Some(mesh));
    }
}

/// A stamp file whose member names a mesh made in code (by hand: no save
/// writes one) is instantiated with that member, without the mesh.
#[test]
fn a_stamp_member_naming_a_mesh_made_in_code_is_instantiated_without_it() {
    let mut stamp = crate_stamp();
    forge_made(&mut stamp.record, stamp.member);
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let mut world = World::new();

    let root =
        khora_data::scene::lay_stamp(&mut world, id, &library).expect("the stamp instantiates");

    let imprint = world.persistent_id(root).expect("an id");
    let lid = world
        .entity_with_id(PersistentId::within(imprint, stamp.member))
        .expect("the member is instantiated");
    assert_eq!(world.get::<AssetRef<Mesh>>(lid), None);
    assert_eq!(world.get::<Name>(lid).map(Name::as_str), Some("Lid"));
}

/// Copying a level that holds an imprint whose member was given a
/// mesh made in code keeps that mesh on the copy's member, the copy an
/// imprint of the same stamp.
#[test]
fn copying_an_imprint_keeps_a_mesh_made_in_code_on_its_member() {
    let stamp = crate_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let (mut world, level, _, made) = level_with_made_lid(stamp.member, id, &library);

    let (copy, report) =
        khora_data::scene::copy_subtree(&mut world, level, &library).expect("the level copies");

    let copied_root = world
        .get::<Children>(copy)
        .expect("the copy has its crate")
        .0[0];
    assert_eq!(
        world.get::<khora_data::ecs::Imprint>(copied_root),
        Some(&khora_data::ecs::Imprint { stamp: id }),
        "the copied crate is no longer an imprint"
    );
    let imprint = world.persistent_id(copied_root).expect("an id");
    let lid = world
        .entity_with_id(PersistentId::within(imprint, stamp.member))
        .expect("the copy's lid");
    assert_eq!(
        world.get::<AssetRef<Mesh>>(lid),
        Some(&made),
        "the copy's lid lost its mesh made in code; the copy reported {:?}",
        report.entries
    );
    assert!(report.is_clean(), "the copy reported {:?}", report.entries);
}

/// A stamp's mesh, replaced on a member by one made in code, is back at the load.
///
/// The scene says it left the made one out, and names no mesh of the member.
#[test]
fn a_mesh_made_in_code_gives_the_stamp_its_own_back() {
    let stamp = crate_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let (world, _, lid, _) = level_with_made_lid(stamp.member, id, &library);
    let lid_id = world.persistent_id(lid).expect("an id");

    let (captured, left_out) =
        khora_data::scene::capture_world_reporting(&world).expect("the scene captures");
    assert_eq!(left_out, [mesh_left_out(lid_id)]);
    let (scene, whole) =
        khora_data::scene::collapse_reporting(&captured, &library, &left_out).expect("collapses");

    assert_eq!(whole, [], "the stamp reads: the crate is a link");
    assert_eq!(scene.imprints.len(), 1);
    assert!(
        !super::sheet_edits::touches(&scene.imprints[0].sheet, lid_id),
        "the lid differs from its stamp by its mesh alone: {:?}",
        scene.imprints[0].sheet
    );
    let loaded = super::stamp_sample::open(&scene, &library);
    let lid = loaded.entity_with_id(lid_id).expect("the lid loads");
    assert_eq!(loaded.get::<AssetRef<Mesh>>(lid), Some(&stamp.mesh));
}

/// A subtree written to a file gives a member's own mesh back in the same way.
#[test]
fn a_subtree_file_gives_a_members_own_mesh_back() {
    let stamp = crate_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let (world, level, lid, _) = level_with_made_lid(stamp.member, id, &library);
    let lid_id = world.persistent_id(lid).expect("an id");

    let (bytes, left_out) =
        serialize_subtree_reporting(&world, level, &library).expect("the level is written");
    assert_eq!(left_out, [mesh_left_out(lid_id)]);
    let mut other = World::new();
    khora_data::scene::instantiate_subtree(&mut other, &bytes, &library).expect("instantiates");

    let meshes: Vec<AssetRef<Mesh>> = other
        .iter_entities()
        .filter_map(|entity| other.get::<AssetRef<Mesh>>(entity).cloned())
        .collect();
    assert_eq!(meshes, [stamp.mesh]);
}

/// Applying a whole imprint to its stamp, a member holding a mesh made in
/// code, never strips the stamp's own mesh from that member: no file can
/// hold the made one, and the apply says nothing of it.
#[test]
fn applying_an_imprint_with_a_mesh_made_in_code_keeps_the_stamps_mesh() {
    let stamp = crate_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let (world, _, lid, _) = level_with_made_lid(stamp.member, id, &library);
    let imprint = khora_data::scene::imprint_of(&world, lid, &library).expect("an imprint");

    let applied = khora_data::scene::apply_to_stamp(
        &world,
        &imprint,
        &khora_data::scene::StampApply::Imprint,
        &library,
    )
    .expect("the imprint applies");

    assert!(
        slot_of(&applied, stamp.member, "AssetRef<Mesh>").is_some(),
        "the stamp's lid lost its mesh {:?}, with no report",
        stamp.mesh
    );
}

/// A scene whose imprint overrides a member's mesh with one made in
/// code (by hand: no save writes one) loads that member without the made
/// mesh, and the load reports it `Dropped` on the member.
#[test]
fn an_imprint_override_naming_a_mesh_made_in_code_is_reported_dropped() {
    let stamp = crate_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let (mut world, _, lid, _) = level_with_made_lid(stamp.member, id, &library);
    let overridden = AssetRef::<Mesh>::Asset(AssetUUID::new());
    assert!(world.set_component(lid, overridden), "the lid is remeshed");
    let lid_id = world.persistent_id(lid).expect("an id");
    let mut scene =
        khora_data::scene::collapse(&capture_world(&world).expect("captures"), &library)
            .expect("the scene collapses");
    let mesh = trait_mut(&mut scene.imprints[0].sheet, "AssetRef<Mesh>", "");
    assert_eq!(mesh.rows, [lid_id]);
    name_made(&mut mesh.values[0]);

    let (expanded, report) =
        khora_data::scene::expand_reporting(&scene, &library).expect("the scene expands");
    let mut loaded = World::new();
    let applied = apply(&mut loaded, &expanded, Identity::Keep).expect("the scene loads");

    let lid = loaded.entity_with_id(lid_id).expect("the lid loads");
    assert_ne!(
        loaded
            .get::<AssetRef<Mesh>>(lid)
            .map(|mesh| matches!(mesh, AssetRef::<Mesh>::Made(_))),
        Some(true),
        "the lid kept a mesh made in code read from a file"
    );
    let reported = report.iter().chain(&applied.report.entries).any(|entry| {
        entry.entity == Some(lid_id)
            && entry.component.as_deref() == Some("AssetRef<Mesh>")
            && entry.kind == ReportKind::Dropped
    });
    assert!(
        reported,
        "the load does not report the override it refused: {report:?} {:?}",
        applied.report.entries
    );
}

/// Rewrites every asset a script value in `record` names as a project asset
/// to name a value made in code, as no save writes it; returns how many.
fn forge_made_script_assets(record: &mut Record) -> usize {
    use khora_data::scene::record::VariantPayload;
    match record {
        Record::Struct { fields, .. } => fields
            .iter_mut()
            .map(|(name, value)| match value {
                Record::Variant { variant, .. } if name == "form" && variant == "Asset" => {
                    *variant = "Made".to_owned();
                    1
                }
                other => forge_made_script_assets(other),
            })
            .sum(),
        Record::Some(inner) | Record::Newtype { value: inner, .. } => {
            forge_made_script_assets(inner)
        }
        Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
            items.iter_mut().map(forge_made_script_assets).sum()
        }
        Record::Map(entries) => entries
            .iter_mut()
            .map(|(_, value)| forge_made_script_assets(value))
            .sum(),
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Newtype(inner) => forge_made_script_assets(inner),
            VariantPayload::Tuple(items) => items.iter_mut().map(forge_made_script_assets).sum(),
            VariantPayload::Struct(fields) => fields
                .iter_mut()
                .map(|(_, value)| forge_made_script_assets(value))
                .sum(),
            VariantPayload::Unit => 0,
        },
        _ => 0,
    }
}

/// **A script field naming a value made in code, written into a scene record
/// (by hand: no save writes one), is dropped with its component on load** and
/// reported `Dropped`, as a reference component's is; the entity keeps its
/// other components.
#[test]
fn a_made_asset_in_a_script_field_read_from_a_file_is_dropped() {
    use khora_core::asset::{kinds, NamedAsset};
    use khora_core::script::{ErgonType, ScriptAsset, ScriptValue};
    use khora_data::ecs::{
        ComponentProvenance, FieldKind, PackedLayout, RuntimeComponentDecl, SemanticDomain,
    };
    let mut src = World::new();
    src.register_runtime_component(RuntimeComponentDecl {
        name: "Stash".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::typed(
            vec![super::declared_components::field(
                "held",
                FieldKind::Value,
                ScriptValue::Null,
            )],
            vec![ErgonType::Any],
        )
        .expect("a valid layout"),
    })
    .expect("`Stash` registers");
    let entity = src.spawn(Transform::identity());
    super::declared_components::attach(
        &mut src,
        entity,
        "Stash",
        ScriptValue::Struct(vec![(
            "held".to_owned(),
            ScriptValue::Asset(ScriptAsset::new(NamedAsset::asset(
                AssetUUID::new(),
                kinds::MESH,
            ))),
        )]),
    );
    let id = src.mark_authored(entity).expect("authored");
    let mut record = capture_world(&src).expect("captures");
    assert_eq!(
        forge_made_script_assets(value_mut(&mut record, id, "Stash")),
        1,
        "the stash records one asset by its form"
    );

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    let loaded = dst.entity_with_id(id).expect("the entity loads");
    assert_eq!(
        super::declared_components::field_of(&dst, loaded, "Stash", "held"),
        None,
        "a stash naming a value made in code was read from a file"
    );
    assert!(
        dst.get::<Transform>(loaded).is_some(),
        "the entity lost its transform"
    );
    assert!(
        applied.report.entries.iter().any(|entry| {
            entry.entity == Some(id)
                && entry.component.as_deref() == Some("Stash")
                && entry.kind == ReportKind::Dropped
        }),
        "the stash dropped is not reported: {:?}",
        applied.report.entries
    );
}

/// Declares `Stash`, one `any` field `held`, in `world`.
fn declare_stash(world: &mut World) {
    use khora_core::script::{ErgonType, ScriptValue};
    use khora_data::ecs::{
        ComponentProvenance, FieldKind, PackedLayout, RuntimeComponentDecl, SemanticDomain,
    };
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Stash".to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::typed(
                vec![super::declared_components::field(
                    "held",
                    FieldKind::Value,
                    ScriptValue::Null,
                )],
                vec![ErgonType::Any],
            )
            .expect("a valid layout"),
        })
        .expect("`Stash` registers");
}

/// The script value naming a mesh `uuid` in `form`.
fn script_mesh(
    uuid: AssetUUID,
    form: khora_core::asset::ReferenceForm,
) -> khora_core::script::ScriptValue {
    use khora_core::asset::{kinds, NamedAsset};
    khora_core::script::ScriptValue::Asset(khora_core::script::ScriptAsset::new(NamedAsset {
        uuid,
        kind: kinds::MESH,
        form,
    }))
}

/// A scene whose hero holds a project mesh in its `Stash`: the world, the
/// hero and the scene captured from it.
fn hero_with_a_stash() -> (World, EntityId, PersistentId, SceneRecord) {
    use khora_core::asset::ReferenceForm;
    let mut world = World::new();
    declare_stash(&mut world);
    let hero = world.spawn((Transform::identity(), Name::new("Hero")));
    super::declared_components::attach(
        &mut world,
        hero,
        "Stash",
        khora_core::script::ScriptValue::Struct(vec![(
            "held".to_owned(),
            script_mesh(AssetUUID::new(), ReferenceForm::Asset),
        )]),
    );
    let id = world.mark_authored(hero).expect("authored");
    let base = capture_world(&world).expect("the scene captures");
    (world, hero, id, base)
}

/// Whether `world`'s `entity` holds, in its `Stash`, a value made in code.
fn stashes_a_made_value(world: &World, entity: EntityId) -> bool {
    matches!(
        super::declared_components::field_of(world, entity, "Stash", "held"),
        Some(khora_core::script::ScriptValue::Asset(asset))
            if asset.form() == khora_core::asset::ReferenceForm::Made
    )
}

/// **A game save over a hero whose script was given a mesh made in code
/// leaves it out and says so**, keeps the hero's other change, and a load of
/// it gives the level's own mesh back.
#[test]
fn a_game_save_reports_a_script_asset_made_in_code_left_out() {
    use khora_core::asset::ReferenceForm;
    let (mut world, hero, hero_id, base) = hero_with_a_stash();
    let authored = super::declared_components::field_of(&world, hero, "Stash", "held");
    super::declared_components::set_field(
        &mut world,
        hero,
        "Stash",
        "held",
        script_mesh(AssetUUID::new(), ReferenceForm::Made),
    );
    world.get_mut::<Name>(hero).expect("named").0 = "Hero, played".into();

    let (save, left_out) =
        khora_data::scene::capture_save_reporting(&world, AssetUUID::new(), &base, &NoStamps)
            .expect("the game captures");
    assert!(
        left_out.iter().any(|entry| entry.entity == Some(hero_id)
            && entry.component.as_deref() == Some("Stash")
            && entry.kind == ReportKind::NotSaved),
        "the save does not report the made value it left out: {left_out:?}"
    );
    let mut loaded = World::new();
    khora_data::scene::compose(&base, &save, &NoStamps)
        .and_then(|record| khora_data::scene::prepare_game(&mut loaded, record))
        .expect("the game prepares")
        .commit(&mut loaded, Identity::Keep);

    let hero = loaded.entity_with_id(hero_id).expect("the hero loads");
    assert_eq!(
        loaded.get::<Name>(hero).map(Name::as_str),
        Some("Hero, played"),
        "the hero's other change is lost"
    );
    assert!(
        !stashes_a_made_value(&loaded, hero),
        "a game save brought back a value made in code"
    );
    assert_eq!(
        super::declared_components::field_of(&loaded, hero, "Stash", "held"),
        authored,
        "the level's own mesh is back"
    );
}

/// What a sheet over `below` would hold of the `Stash` of `id`, had `world`
/// written the asset in it as one made in code.
fn made_stash_columns(
    below: &SceneRecord,
    world: &World,
    id: PersistentId,
) -> Vec<khora_data::scene::TraitColumn> {
    let mut now = capture_world(world).expect("captures");
    assert_eq!(
        forge_made_script_assets(value_mut(&mut now, id, "Stash")),
        1,
        "the stash records one asset by its form"
    );
    let mut columns = khora_data::scene::Sheet::between(below, &now).traits;
    columns.retain(|column| column.component == "Stash");
    assert!(!columns.is_empty(), "the stash differs");
    columns
}

/// **A game save file naming a script asset made in code (by hand: no save
/// writes one) loads without it**, reported `Dropped` on the hero.
#[test]
fn a_game_save_file_naming_a_script_asset_made_in_code_drops_it() {
    use khora_core::asset::ReferenceForm;
    let (mut world, hero, hero_id, base) = hero_with_a_stash();
    super::declared_components::set_field(
        &mut world,
        hero,
        "Stash",
        "held",
        script_mesh(AssetUUID::new(), ReferenceForm::Asset),
    );
    let mut save = khora_data::scene::capture_save(&world, AssetUUID::new(), &base, &NoStamps)
        .expect("the game captures");
    save.sheet.traits = made_stash_columns(&base, &world, hero_id);

    let mut loaded = World::new();
    let applied = khora_data::scene::compose(&base, &save, &NoStamps)
        .and_then(|record| khora_data::scene::prepare_game(&mut loaded, record))
        .expect("the game prepares")
        .commit(&mut loaded, Identity::Keep);

    let hero = loaded.entity_with_id(hero_id).expect("the hero loads");
    assert!(
        !stashes_a_made_value(&loaded, hero),
        "a game save file gave back a value made in code"
    );
    assert!(
        applied.report.entries.iter().any(|entry| {
            entry.entity == Some(hero_id)
                && entry.component.as_deref() == Some("Stash")
                && entry.kind == ReportKind::Dropped
        }),
        "the load does not report the stash it refused: {:?}",
        applied.report.entries
    );
}

/// A stamp whose member holds a project mesh in its `Stash`, by its ids.
fn stash_stamp() -> Crate {
    use khora_core::asset::ReferenceForm;
    let mut world = World::new();
    declare_stash(&mut world);
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    let member = world.spawn((Transform::identity(), Name::new("Lid")));
    world.set_parent(member, Some(root));
    super::declared_components::attach(
        &mut world,
        member,
        "Stash",
        khora_core::script::ScriptValue::Struct(vec![(
            "held".to_owned(),
            script_mesh(AssetUUID::new(), ReferenceForm::Asset),
        )]),
    );
    world.mark_authored(root).expect("authored");
    let member = world.mark_authored(member).expect("authored");
    Crate {
        record: khora_data::scene::capture_subtree(&world, root).expect("the crate captures"),
        member,
        mesh: AssetRef::<Mesh>::Asset(AssetUUID::new()),
    }
}

/// **A scene whose imprint overrides a member's script asset with
/// one made in code (by hand: no save writes one) loads the member without
/// it**, and the load reports it `Dropped` on the member.
#[test]
fn an_imprint_override_naming_a_script_asset_made_in_code_is_reported_dropped() {
    use khora_core::asset::ReferenceForm;
    let stamp = stash_stamp();
    let id = AssetUUID::new();
    let library = super::stamp_sample::Library::default().with(id, stamp.record.clone());
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    world.mark_authored(level).expect("authored");
    let root =
        khora_data::scene::lay_stamp(&mut world, id, &library).expect("the crate instantiates");
    world.set_parent(root, Some(level));
    let imprint = world.persistent_id(root).expect("an id");
    let lid_id = PersistentId::within(imprint, stamp.member);
    let lid = world.entity_with_id(lid_id).expect("the imprint's lid");
    let below = capture_world(&world).expect("captures");
    super::declared_components::set_field(
        &mut world,
        lid,
        "Stash",
        "held",
        script_mesh(AssetUUID::new(), ReferenceForm::Asset),
    );
    let mut scene =
        khora_data::scene::collapse(&capture_world(&world).expect("captures"), &library)
            .expect("the scene collapses");
    scene.imprints[0].sheet.traits = made_stash_columns(&below, &world, lid_id);

    let (expanded, report) =
        khora_data::scene::expand_reporting(&scene, &library).expect("the scene expands");
    let mut loaded = World::new();
    let applied = apply(&mut loaded, &expanded, Identity::Keep).expect("the scene loads");

    let lid = loaded.entity_with_id(lid_id).expect("the lid loads");
    assert!(
        !stashes_a_made_value(&loaded, lid),
        "the lid kept a value made in code read from a file"
    );
    let reported = report.iter().chain(&applied.report.entries).any(|entry| {
        entry.entity == Some(lid_id)
            && entry.component.as_deref() == Some("Stash")
            && entry.kind == ReportKind::Dropped
    });
    assert!(
        reported,
        "the load does not report the override it refused: {report:?} {:?}",
        applied.report.entries
    );
}

/// **A scene file naming a script asset made in code drops it in every
/// encoding**: written by hand into the record, then into a file and read
/// back, the stash is still refused and reported `Dropped`.
#[test]
fn a_made_script_asset_in_a_scene_file_is_dropped_in_every_encoding() {
    let (_, _, id, mut record) = hero_with_a_stash();
    assert_eq!(
        forge_made_script_assets(value_mut(&mut record, id, "Stash")),
        1,
        "the stash records one asset by its form"
    );
    let mut kept = Vec::new();
    for (name, encoding) in every_encoding() {
        let read = through(&record, name, encoding);
        let mut loaded = World::new();
        let applied = apply(&mut loaded, &read, Identity::Keep)
            .unwrap_or_else(|e| panic!("{name}: the scene loads: {}", e.message));
        let hero = loaded.entity_with_id(id).expect("the hero loads");
        let reported = applied.report.entries.iter().any(|entry| {
            entry.entity == Some(id)
                && entry.component.as_deref() == Some("Stash")
                && entry.kind == ReportKind::Dropped
        });
        if stashes_a_made_value(&loaded, hero) || !reported {
            kept.push(format!(
                "{name}: kept {:?}, reported {:?}",
                super::declared_components::field_of(&loaded, hero, "Stash", "held"),
                applied.report.entries
            ));
        }
    }
    assert!(
        kept.is_empty(),
        "a value made in code was read from a file: {kept:#?}"
    );
}
