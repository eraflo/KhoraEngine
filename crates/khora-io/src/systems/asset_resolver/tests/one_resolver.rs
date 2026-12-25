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

//! One resolver over every reference: whatever holds it, a component field or
//! a resource, of any kind; asked on a change or an event, never every frame.

use khora_core::asset::{kinds, ProceduralMesh};
use khora_data::assets::AssetReferenceRegistration;
use khora_data::ecs::{Component, SemanticDomain};
use khora_data::gpu::EnvironmentMap;

use super::watched_references::{kmat, png, Project};
use super::*;
use crate::asset::MeshDispatcher;

/// An OBJ of one triangle, a mesh the mesh decoder reads.
const TRIANGLE_OBJ: &[u8] = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

/// A gear: the mesh it is shaped as and the textures painted on it, held in
/// fields of a component of its own.
#[derive(Debug, Clone, serde::Serialize)]
struct Gear {
    shape: AssetRef<Mesh>,
    paints: Vec<AssetRef<CpuTexture>>,
}

impl Component for Gear {}

/// A livery: the material its coat is painted with, held in a field.
#[derive(Debug, Clone, serde::Serialize)]
struct Livery {
    coat: AssetRef<Box<dyn Material>>,
}

impl Component for Livery {}

/// Says the component's saved form names assets: it holds references.
fn names_assets() -> bool {
    true
}

inventory::submit! {
    AssetReferenceRegistration::component::<Gear>("Gear", names_assets)
}

inventory::submit! {
    AssetReferenceRegistration::component::<Livery>("Livery", names_assets)
}

/// A project of `files` whose service also decodes meshes.
fn project_with_meshes(files: &[(&str, Vec<u8>)]) -> Project {
    let project = Project::new(files);
    project
        .service
        .lock()
        .expect("the service's lock")
        .register_decoder::<Mesh>(kinds::MESH.name(), MeshDispatcher::default());
    project
}

/// Runs frames until nothing more is filed, each followed by the `loading` family's run.
fn settle(project: &Project, world: &mut World) {
    crate::systems::asset_intake::tests::settle(&project.runtime, world, |world| {
        project.frame(world);
    });
}

/// The assets whose decode the project's service has filed and not taken in.
fn in_flight(project: &Project) -> HashSet<(AssetUUID, TypeId)> {
    project
        .service
        .lock()
        .expect("the service's lock")
        .in_flight()
}

/// The `.kmat` of a `StandardMaterial` whose base colour names `base` and
/// whose normal map names `normal`.
fn kmat_naming(base: AssetUUID, normal: AssetUUID) -> Vec<u8> {
    let normal = serde_json::to_value(normal)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .expect("AssetUUID serializes to a string");
    String::from_utf8(kmat(0.4, Some(base)))
        .expect("a .kmat is text")
        .replace(
            "\"normal_map\": ()",
            &format!("\"normal_map\": \"{normal}\""),
        )
        .into_bytes()
}

/// A material reference carrying an inline material of colour `red`.
fn inline(red: f32) -> AssetRef<Box<dyn Material>> {
    AssetRef::Local(InlineMaterial::new(Box::new(StandardMaterial {
        base_color: LinearRgba::new(red, 0.5, 0.5, 1.0),
        ..Default::default()
    })))
}

thread_local! {
    static WARNINGS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The warnings logged on the thread that logged them, so tests running side
/// by side do not read each other's.
struct ThreadWarnings;

impl log::Log for ThreadWarnings {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let line = record.args().to_string();
            WARNINGS.with(|warnings| warnings.borrow_mut().push(line));
        }
    }

    fn flush(&self) {}
}

static THREAD_WARNINGS: ThreadWarnings = ThreadWarnings;

/// Starts recording this thread's warnings afresh.
fn record_warnings() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        if log::set_logger(&THREAD_WARNINGS).is_ok() {
            log::set_max_level(log::LevelFilter::Warn);
        }
    });
    WARNINGS.with(|warnings| warnings.borrow_mut().clear());
}

/// The warnings recorded on this thread since [`record_warnings`] that name `uuid`.
fn warnings_naming(uuid: AssetUUID) -> Vec<String> {
    let uuid = uuid.to_string();
    WARNINGS.with(|warnings| {
        warnings
            .borrow()
            .iter()
            .filter(|line| line.contains(&uuid))
            .cloned()
            .collect()
    })
}

/// The layout of a script-declared component of `fields`: name, type, default.
fn script_layout(
    fields: &[(
        &str,
        khora_core::script::ErgonType,
        khora_core::script::ScriptValue,
    )],
) -> khora_data::ecs::PackedLayout {
    use khora_data::ecs::{FieldKind, PackedField, PackedLayout};

    PackedLayout::typed(
        fields
            .iter()
            .map(|(name, ty, default)| PackedField {
                name: (*name).to_owned(),
                kind: FieldKind::of(ty),
                default: default.clone(),
            })
            .collect(),
        fields.iter().map(|(_, ty, _)| ty.clone()).collect(),
    )
    .expect("a valid layout")
}

/// Declares the script component `name` of `fields` in `world`; returns its key.
fn declare(
    world: &mut World,
    name: &str,
    fields: &[(
        &str,
        khora_core::script::ErgonType,
        khora_core::script::ScriptValue,
    )],
) -> khora_data::ecs::ComponentKey {
    use khora_data::ecs::{ComponentProvenance, RuntimeComponentDecl};

    world
        .register_runtime_component(RuntimeComponentDecl {
            name: name.to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: script_layout(fields),
        })
        .expect("the component registers")
}

/// `ty?`.
fn optional(ty: khora_core::script::ErgonType) -> khora_core::script::ErgonType {
    khora_core::script::ErgonType::Optional(Box::new(ty))
}

/// Declares `Portal { Scene? next; int visits; }` in `world`; returns its key.
fn declare_portal(world: &mut World) -> khora_data::ecs::ComponentKey {
    use khora_core::script::{ErgonType, ScriptValue};

    declare(
        world,
        "Portal",
        &[
            (
                "next",
                optional(ErgonType::Asset(kinds::SCENE)),
                ScriptValue::Null,
            ),
            ("visits", ErgonType::Int, ScriptValue::Int(0)),
        ],
    )
}

/// Once everything named has landed or failed, a frame asks for nothing:
/// it files no request, reads no reference row, and reads no holder whole.
#[test]
fn nothing_is_asked_on_a_quiet_frame() {
    let (texture_path, wall_path, broken_path, rock_path) = (
        "textures/wall.png",
        "materials/wall.kmat",
        "materials/broken.kmat",
        "meshes/rock.obj",
    );
    let wall_texture = AssetUUID::new_v5(texture_path);
    let project = project_with_meshes(&[
        (texture_path, png(2, 2)),
        (wall_path, kmat(0.5, Some(wall_texture))),
        (broken_path, b"not a material".to_vec()),
        (rock_path, TRIANGLE_OBJ.to_vec()),
    ]);
    let mut world = World::new();
    world.spawn((
        AssetRef::<Mesh>::Asset(AssetUUID::new_v5(rock_path)),
        AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new_v5(wall_path)),
    ));
    world.spawn((
        AssetRef::<Mesh>::Local(ProceduralMesh::unit_cube()),
        AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new_v5(broken_path)),
    ));
    world.spawn((
        AssetRef::<Mesh>::Asset(AssetUUID::new_v5("meshes/never_there.obj")),
        inline(0.3),
    ));
    settle(&project, &mut world);
    assert!(
        project.stored::<CpuTexture>(&wall_texture).is_some(),
        "the premise: the wall's texture landed"
    );

    for frame in 0..100 {
        assert_eq!(
            project.frame(&mut world),
            Resolved::default(),
            "frame {frame}: no row read, no reconcile, nothing asked"
        );
        assert_eq!(project.decode(), 0, "frame {frame}: no request filed");
    }
}

/// A material whose decode failed is asked again once its file changes: it
/// is decoded once, and lands.
#[test]
fn a_failed_asset_is_asked_again_when_its_file_changes() {
    let kmat_path = "materials/broken.kmat";
    let mat = AssetUUID::new_v5(kmat_path);
    let project = Project::new(&[(kmat_path, b"not a material".to_vec())]);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(mat));

    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "the material is filed for decoding");
    for frame in 0..3 {
        project.frame(&mut world);
        assert_eq!(project.decode(), 0, "frame {frame}: the failure is kept");
    }

    project.write(kmat_path, &kmat(0.7, None));
    project.invalidate(&mat);
    assert!(
        project.frame(&mut world).reconciled,
        "the changed file asks for every reference to be read"
    );
    assert_eq!(project.decode(), 1, "the fixed material is decoded once");
    project.frame(&mut world);
    assert_eq!(
        project.stored_roughness(&mat),
        Some(0.7),
        "the fixed material lands"
    );
    assert_eq!(project.decode(), 0, "and is not asked again");
}

/// The references in the fields of any component holding them are asked
/// for, whatever their kind, and land.
#[test]
fn a_reference_in_a_field_of_any_component_is_requested() {
    let (mesh_path, rust_path, oil_path) =
        ("meshes/gear.obj", "textures/rust.png", "textures/oil.png");
    let (mesh, rust, oil) = (
        AssetUUID::new_v5(mesh_path),
        AssetUUID::new_v5(rust_path),
        AssetUUID::new_v5(oil_path),
    );
    let project = project_with_meshes(&[
        (mesh_path, TRIANGLE_OBJ.to_vec()),
        (rust_path, png(2, 2)),
        (oil_path, png(3, 3)),
    ]);
    let mut world = World::new();
    world.register_component::<Gear>(SemanticDomain::Render);
    world.spawn(Gear {
        shape: AssetRef::Asset(mesh),
        paints: vec![AssetRef::Asset(rust), AssetRef::Asset(oil)],
    });

    settle(&project, &mut world);

    assert!(project.stored::<Mesh>(&mesh).is_some(), "the mesh lands");
    assert!(
        project.stored::<CpuTexture>(&rust).is_some(),
        "the first texture lands"
    );
    assert!(
        project.stored::<CpuTexture>(&oil).is_some(),
        "the second texture lands"
    );
}

/// Two entities carrying equal inline materials in a field share one copy
/// in the store, built once.
#[test]
fn a_local_source_in_a_field_is_built_once() {
    let project = Project::new(&[]);
    let mut world = World::new();
    world.register_component::<Livery>(SemanticDomain::Render);
    let coat = inline(0.6);
    let uuid = coat.uuid();
    watch::<Box<dyn Material>>(&project.store);
    world.spawn(Livery { coat: coat.clone() });
    world.spawn(Livery { coat });

    settle(&project, &mut world);
    project.frame(&mut world);

    assert!(
        project.stored::<Box<dyn Material>>(&uuid).is_some(),
        "the inline material is in the store under its content uuid"
    );
    assert_eq!(
        arrived::<Box<dyn Material>>(&project.store),
        vec![Arrival {
            uuid,
            kind: ArrivalKind::Landed,
        }],
        "one copy, built once"
    );
}

/// A reference to a value made in code the store does not hold is never
/// asked of a file.
#[test]
fn a_made_reference_is_never_requested() {
    let project = Project::new(&[]);
    let made = AssetUUID::new();
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Made(made));

    for frame in 0..3 {
        assert_eq!(
            project.frame(&mut world).requested,
            0,
            "frame {frame}: a made value is not asked for"
        );
        assert_eq!(project.decode(), 0, "frame {frame}: no request filed");
    }
    assert!(
        in_flight(&project).iter().all(|(uuid, _)| *uuid != made),
        "a made value is never in flight"
    );
    assert!(project.stored::<Mesh>(&made).is_none());
}

/// Returns the problems `problems` holds of the references that name `uuid`.
fn reference_problems_naming(
    problems: &khora_core::problems::Problems,
    uuid: AssetUUID,
) -> Vec<khora_core::problems::Problem> {
    let uuid = uuid.to_string();
    problems
        .of_source(&khora_core::problems::ProblemSource::References)
        .into_iter()
        .filter(|problem| {
            [
                Some(&problem.message),
                problem.note.as_ref(),
                problem.module.as_ref(),
                problem.component.as_ref(),
                problem.field.as_ref(),
            ]
            .into_iter()
            .flatten()
            .any(|text| text.contains(&uuid))
        })
        .collect()
}

/// **A value made in code gone from the store is reported once.**
///
/// A mesh made in code is named and held. Once it is taken out of the store,
/// the frames that read every reference again, one after another, leave one
/// problem of the references naming it, and no warning each time; once the
/// mesh is stored again, the problem is cleared.
#[test]
fn a_made_value_gone_is_reported_once() {
    use khora_core::problems::Problems;

    let mut project = Project::new(&[]);
    let problems = std::sync::Arc::new(Problems::default());
    project
        .runtime
        .resources
        .insert(std::sync::Arc::clone(&problems));
    let made = AssetUUID::new();
    let mesh = AssetHandle::new(ProceduralMesh::unit_cube().build().expect("a cube builds"));
    let store_mesh = |project: &Project| {
        project
            .store
            .store::<Mesh>()
            .write()
            .expect("the store's lock")
            .insert(made, mesh.clone());
    };
    store_mesh(&project);
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Made(made));
    for _ in 0..2 {
        project.frame(&mut world);
    }
    assert!(
        reference_problems_naming(&problems, made).is_empty(),
        "the premise: a made value the store holds is no problem"
    );

    record_warnings();
    project
        .store
        .store::<Mesh>()
        .write()
        .expect("the store's lock")
        .remove(&made);
    for frame in 0..6 {
        // Any invalidation asks the resolver to read every reference again.
        project.invalidate(&AssetUUID::new());
        assert!(
            project.frame(&mut world).reconciled,
            "the premise: frame {frame} reads every reference"
        );
    }

    let reported = reference_problems_naming(&problems, made);
    assert_eq!(
        reported.len(),
        1,
        "the made value gone is reported once: {reported:?}"
    );
    let warned = warnings_naming(made);
    assert!(
        warned.len() <= 1,
        "the made value gone is warned about {} times over 6 reads: {warned:?}",
        warned.len()
    );

    store_mesh(&project);
    for _ in 0..2 {
        project.frame(&mut world);
    }
    assert!(
        reference_problems_naming(&problems, made).is_empty(),
        "the problem is cleared once the made value is stored again"
    );
}

/// **A made value gone is no problem once nothing names it.**
///
/// A mesh made in code, named by one entity, is taken out of the store: one
/// problem of the references names it. The entity is despawned: nothing names
/// the mesh any more, and its problem leaves within a few frames.
#[test]
fn a_made_value_gone_is_no_problem_once_nothing_names_it() {
    use khora_core::problems::Problems;

    let mut project = Project::new(&[]);
    let problems = std::sync::Arc::new(Problems::default());
    project
        .runtime
        .resources
        .insert(std::sync::Arc::clone(&problems));
    let made = AssetUUID::new();
    project
        .store
        .store::<Mesh>()
        .write()
        .expect("the store's lock")
        .insert(
            made,
            AssetHandle::new(ProceduralMesh::unit_cube().build().expect("a cube builds")),
        );
    let mut world = World::new();
    let holder = world.spawn(AssetRef::<Mesh>::Made(made));
    for _ in 0..2 {
        project.frame(&mut world);
    }
    project
        .store
        .store::<Mesh>()
        .write()
        .expect("the store's lock")
        .remove(&made);
    project.frame(&mut world);
    assert_eq!(
        reference_problems_naming(&problems, made).len(),
        1,
        "the premise: the made value gone is reported"
    );

    assert!(
        world.despawn(holder),
        "the premise: the holder is despawned"
    );
    for _ in 0..3 {
        project.frame(&mut world);
    }
    assert!(
        reference_problems_naming(&problems, made).is_empty(),
        "a made value nothing names is still reported: {:?}",
        reference_problems_naming(&problems, made)
    );
}

/// The textures a landed material names are asked for when it lands, and land.
#[test]
fn the_dependencies_of_a_landed_value_are_requested() {
    let (base_path, normal_path, kmat_path) = (
        "textures/base.png",
        "textures/normal.png",
        "materials/brick.kmat",
    );
    let (base, normal, mat) = (
        AssetUUID::new_v5(base_path),
        AssetUUID::new_v5(normal_path),
        AssetUUID::new_v5(kmat_path),
    );
    let project = Project::new(&[
        (base_path, png(2, 2)),
        (normal_path, png(4, 4)),
        (kmat_path, kmat_naming(base, normal)),
    ]);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(mat));

    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "the material is filed");
    project.frame(&mut world);
    assert!(
        project.stored::<Box<dyn Material>>(&mat).is_some(),
        "the premise: the material landed"
    );
    assert_eq!(
        project.decode(),
        2,
        "the two textures it names are asked for"
    );
    project.frame(&mut world);

    assert!(
        project.stored::<CpuTexture>(&base).is_some(),
        "the base colour lands"
    );
    assert!(
        project.stored::<CpuTexture>(&normal).is_some(),
        "the normal map lands"
    );
}

/// The texture of the environment map, a resource, is asked for and lands.
#[test]
fn the_environment_map_texture_is_requested() {
    let sky_path = "textures/sky.png";
    let sky = AssetUUID::new_v5(sky_path);
    let mut project = Project::new(&[(sky_path, png(4, 2))]);
    project
        .runtime
        .resources
        .insert(EnvironmentMap::from_asset(sky));
    let mut world = World::new();

    settle(&project, &mut world);

    assert!(
        project.stored::<CpuTexture>(&sky).is_some(),
        "the environment map's texture lands"
    );
}

/// A texture that failed, named by a stored material only, lands once fixed
/// on disk: its invalidation reads what the stored values name.
#[test]
fn a_texture_fixed_on_disk_lands_for_the_material_naming_it() {
    let (texture_path, kmat_path) = ("textures/crack.png", "materials/wall.kmat");
    let (texture, mat) = (
        AssetUUID::new_v5(texture_path),
        AssetUUID::new_v5(kmat_path),
    );
    let project = Project::new(&[
        (texture_path, b"not a png".to_vec()),
        (kmat_path, kmat(0.5, Some(texture))),
    ]);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(mat));
    settle(&project, &mut world);
    assert!(
        project.stored::<Box<dyn Material>>(&mat).is_some(),
        "the premise: the material landed"
    );
    assert!(
        project.stored::<CpuTexture>(&texture).is_none(),
        "the premise: its texture failed"
    );

    project.write(texture_path, &png(2, 2));
    project.invalidate(&texture);
    assert!(
        project.frame(&mut world).reconciled,
        "the changed file asks for every reference to be read"
    );
    assert_eq!(project.decode(), 1, "the fixed texture is asked for");
    project.frame(&mut world);

    assert!(
        project.stored::<CpuTexture>(&texture).is_some(),
        "the fixed texture lands for the material naming it"
    );
}

/// A texture made in code and held by the store, named by a material made in
/// code, is never asked of a file: no index lists it, and the store already
/// holds what it names.
#[test]
fn a_texture_made_in_code_a_stored_material_names_is_asked_of_no_file() {
    let project = Project::new(&[]);
    let (texture, material) = (AssetUUID::new(), AssetUUID::new());
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Made(material));
    settle(&project, &mut world);

    let pixel = CpuTexture::from_rgba32f(1, 1, &[1.0, 0.5, 0.25, 1.0]).expect("one pixel");
    project
        .store
        .store::<CpuTexture>()
        .write()
        .expect("the store's lock")
        .insert(texture, AssetHandle::new(pixel));
    let painted: Box<dyn Material> = Box::new(StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    });
    project
        .store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the store's lock")
        .insert(material, AssetHandle::new(painted));

    project.frame(&mut world);

    assert!(
        in_flight(&project).iter().all(|(uuid, _)| *uuid != texture),
        "the texture the store holds is not filed for decoding"
    );
    assert_eq!(project.decode(), 0, "no decode is filed");
    assert!(
        project.stored::<CpuTexture>(&texture).is_some(),
        "the texture made in code is still served"
    );
}

/// A scene a script field names is no value the resolver loads: a row
/// written frame after frame does not warn frame after frame.
#[test]
fn a_scene_named_by_a_written_script_field_is_not_warned_every_frame() {
    use khora_core::script::ScriptValue;

    let project = Project::new(&[]);
    let mut world = World::new();
    let portal = declare_portal(&mut world);
    let next = AssetUUID::new_v5("scenes/level_2.kscene");
    let entity = world.spawn(khora_data::ecs::Transform::identity());
    world
        .add_runtime_component(
            entity,
            portal,
            &ScriptValue::Struct(vec![(
                "next".to_owned(),
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(next, kinds::SCENE),
                )),
            )]),
        )
        .expect("`Portal` attaches");
    record_warnings();

    for visits in 1..=10 {
        world
            .row_mut(entity, portal)
            .expect("the portal's row")
            .set_field(1, &ScriptValue::Int(visits))
            .expect("`visits` takes an int");
        project.frame(&mut world);
    }

    let warned = warnings_naming(next);
    assert!(
        warned.len() <= 1,
        "the scene is warned about {} times over 10 frames: {warned:?}",
        warned.len()
    );
}

/// A texture a script field names is asked for and lands; once the field
/// names another, that one is asked for on the next frame, and a frame after
/// asks for nothing.
#[test]
fn a_texture_a_script_field_names_is_requested_when_written() {
    use khora_core::script::{ErgonType, ScriptValue};

    let (red_path, blue_path) = ("textures/red.png", "textures/blue.png");
    let (red, blue) = (AssetUUID::new_v5(red_path), AssetUUID::new_v5(blue_path));
    let project = Project::new(&[(red_path, png(2, 2)), (blue_path, png(3, 3))]);
    let mut world = World::new();
    let banner = declare(
        &mut world,
        "Banner",
        &[(
            "flag",
            optional(ErgonType::Asset(kinds::TEXTURE)),
            ScriptValue::Null,
        )],
    );
    let entity = world.spawn(khora_data::ecs::Transform::identity());
    world
        .add_runtime_component(
            entity,
            banner,
            &ScriptValue::Struct(vec![(
                "flag".to_owned(),
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(red, kinds::TEXTURE),
                )),
            )]),
        )
        .expect("`Banner` attaches");
    assert!(
        world.is_observed(banner),
        "a script component naming an asset is observed once declared"
    );
    settle(&project, &mut world);
    assert!(
        project.stored::<CpuTexture>(&red).is_some(),
        "the texture the field names lands"
    );

    world
        .row_mut(entity, banner)
        .expect("the banner's row")
        .set_field(
            0,
            &ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(blue, kinds::TEXTURE),
            )),
        )
        .expect("`flag` takes a texture");
    assert!(
        project.frame(&mut world).requested > 0,
        "the written row is read on the next frame"
    );
    assert_eq!(project.decode(), 1, "the new texture is filed");
    project.frame(&mut world);
    assert!(
        project.stored::<CpuTexture>(&blue).is_some(),
        "the texture the field names now lands"
    );
    assert_eq!(
        project.frame(&mut world),
        Resolved::default(),
        "a frame after asks for nothing"
    );
}

/// A script component that named no asset, relaid out to name one, has the
/// texture a row is then given asked for, and that row alone read.
#[test]
fn a_script_component_relaid_out_to_name_a_texture_has_it_requested() {
    use khora_core::script::{ErgonType, ScriptValue};

    let flag_path = "textures/flag.png";
    let flag = AssetUUID::new_v5(flag_path);
    let project = Project::new(&[(flag_path, png(2, 2))]);
    let mut world = World::new();
    let plain = [("height", ErgonType::Int, ScriptValue::Int(1))];
    let pole = declare(&mut world, "Pole", &plain);
    let entities: Vec<_> = (0..3)
        .map(|_| {
            let entity = world.spawn(khora_data::ecs::Transform::identity());
            world
                .add_runtime_component(entity, pole, &ScriptValue::Struct(Vec::new()))
                .expect("`Pole` attaches");
            entity
        })
        .collect();
    settle(&project, &mut world);

    let relaid = [
        ("height", ErgonType::Int, ScriptValue::Int(1)),
        (
            "flag",
            optional(ErgonType::Asset(kinds::TEXTURE)),
            ScriptValue::Null,
        ),
    ];
    world
        .relayout(pole, script_layout(&relaid))
        .expect("`Pole` is relaid out");
    assert!(
        world.is_observed(pole),
        "a script component relaid out to name an asset is observed"
    );
    project.frame(&mut world);
    world
        .row_mut(entities[1], pole)
        .expect("the pole's row")
        .set_field(
            1,
            &ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(flag, kinds::TEXTURE),
            )),
        )
        .expect("`flag` takes a texture");
    settle(&project, &mut world);

    assert!(
        project.stored::<CpuTexture>(&flag).is_some(),
        "the texture the relaid-out field names lands"
    );
}

/// A mesh taken out of the store while an entity names it is asked for
/// again, with no file changed and no holder read whole.
#[test]
fn a_named_mesh_gone_from_the_store_is_asked_again() {
    let mesh_path = "meshes/rock.obj";
    let mesh = AssetUUID::new_v5(mesh_path);
    let project = project_with_meshes(&[(mesh_path, TRIANGLE_OBJ.to_vec())]);
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(mesh));
    settle(&project, &mut world);
    assert!(
        project.stored::<Mesh>(&mesh).is_some(),
        "the premise: landed"
    );

    project
        .store
        .store::<Mesh>()
        .write()
        .expect("the store's lock")
        .remove(&mesh);
    assert!(
        !project.frame(&mut world).reconciled,
        "a copy gone is asked for alone"
    );
    assert_eq!(project.decode(), 1, "the mesh is filed again");
    project.frame(&mut world);

    assert!(
        project.stored::<Mesh>(&mesh).is_some(),
        "the mesh the entity names is back in the store"
    );
}

/// A mesh a full backlog refused is asked for again on a later frame, once
/// the backlog has room, with no reference written since.
#[test]
fn a_mesh_a_full_backlog_refused_is_asked_again() {
    let mesh_path = "meshes/rock.obj";
    let mesh = AssetUUID::new_v5(mesh_path);
    let project = project_with_meshes(&[(mesh_path, TRIANGLE_OBJ.to_vec())]);
    let mut world = World::new();
    settle(&project, &mut world);
    let requests = project
        .service
        .lock()
        .expect("the service's lock")
        .decode_requests();
    let dropped = requests.dropped();
    let mut filler = 0;
    while requests.dropped() == dropped {
        requests.send(khora_core::asset::DecodeRequest {
            uuid: AssetUUID::new_v5(&format!("filler/{filler}")),
            type_id: TypeId::of::<Mesh>(),
            generation: 0,
        });
        filler += 1;
    }

    world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.frame(&mut world);
    assert!(
        in_flight(&project).iter().all(|(uuid, _)| *uuid != mesh),
        "the premise: the full backlog refused the mesh"
    );
    requests.drain();
    assert!(
        project.frame(&mut world).reconciled,
        "the refusal asks every reference to be read"
    );
    assert_eq!(project.decode(), 1, "the mesh is filed again");
    project.frame(&mut world);

    assert!(
        project.stored::<Mesh>(&mesh).is_some(),
        "the refused mesh lands"
    );
}

/// A decode turned down at the boundary, its file changed while it was out,
/// is asked for again: the reconcile its change asked for ran before it
/// was turned down.
#[test]
fn a_decode_turned_down_after_its_change_was_read_is_asked_again() {
    let mesh_path = "meshes/rock.obj";
    let mesh = AssetUUID::new_v5(mesh_path);
    let project = project_with_meshes(&[(mesh_path, TRIANGLE_OBJ.to_vec())]);
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.frame(&mut world);
    assert_eq!(
        in_flight(&project),
        HashSet::from([(mesh, TypeId::of::<Mesh>())]),
        "the premise: the mesh is filed"
    );

    project.invalidate(&mesh);
    assert!(
        project.frame(&mut world).reconciled,
        "the change is read while the decode is out"
    );
    assert_eq!(project.decode(), 1, "the decode filed before the change");
    assert!(
        project.frame(&mut world).reconciled,
        "the decode turned down asks every reference to be read"
    );
    assert_eq!(project.decode(), 1, "the mesh is filed again");
    project.frame(&mut world);

    assert!(
        project.stored::<Mesh>(&mesh).is_some(),
        "the mesh lands once decoded after its change"
    );
}
