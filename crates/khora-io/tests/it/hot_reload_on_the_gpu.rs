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

//! A changed mesh or texture file reaches the GPU copies every entity naming
//! it draws, through the copy the reload replaces in the asset store: no
//! entity is given or stripped of anything.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_core::asset::{
    AssetDecoding, AssetHandle, AssetUUID, InlineMaterial, Material, ProceduralMesh,
    StandardMaterial,
};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::traits::{GraphicsDevice, PipelineSystem};
use khora_core::residency::Residency;
use khora_core::time::SharedTime;
use khora_core::Runtime;
use khora_data::assets::{CpuReaderRegistration, LivenessConfig};
use khora_data::ecs::{AssetRef, DataSystemRegistration, Observer, SystemContext, World};
use khora_data::gpu::SharedSamplers;
use khora_data::residency::{MaterialOnGpu, TextureOnGpu, Wanted};
use khora_data::{AssetEviction, AssetStore};
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_telemetry::MetricsRegistry;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind, GpuObject};

/// A triangle, as an OBJ file.
const TRIANGLE_OBJ: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
/// A quad: the decoder gives each of its two triangles its own vertices.
const QUAD_OBJ: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n";

// The editor's picking and the unlit draws read every named mesh and material
// on the CPU, so the engine never sheds their bytes; these tests declare the
// same readers.
inventory::submit!(CpuReaderRegistration::of::<Mesh>(
    "hot_reload_tests",
    Wanted::Named
));
inventory::submit!(CpuReaderRegistration::of::<Box<dyn Material>>(
    "hot_reload_tests",
    Wanted::Named
));

/// The registered data system called `name`.
fn data_system(name: &str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not registered"))
}

/// A real square PNG of `side` pixels, of one colour.
fn png(side: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        side,
        side,
        image::Rgba([200, 100, 50, 255]),
    ))
    .write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .expect("encodes a png");
    bytes
}

/// The `.kmat` form of a default `StandardMaterial` whose base colour is the texture `texture`.
fn kmat(texture: AssetUUID) -> Vec<u8> {
    let texture = serde_json::to_value(texture)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .expect("an AssetUUID serializes to a string");
    format!(
        r#"{{
            "type_name": "StandardMaterial",
            "material": {{
                "base_color": {{ "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 }},
                "base_color_texture": "{texture}",
                "metallic": 0.0,
                "roughness": 0.5,
                "metallic_roughness_texture": (),
                "normal_map": (),
                "occlusion_map": (),
                "emissive": {{ "r": 0.0, "g": 0.0, "b": 0.0, "a": 1.0 }},
                "emissive_texture": (),
                "alpha_mode": "Opaque",
                "alpha_cutoff": 0.5,
                "double_sided": false,
            }},
        }}"#
    )
    .into_bytes()
}

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join("assets").join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("makes the folder");
    std::fs::write(path, bytes).expect("writes the file");
}

/// Gives `runtime` a clock and a liveness under which a copy nothing names is
/// freed by the first maintenance that sees it unnamed: no floor of runs, no sleep.
fn free_unnamed_at_once(runtime: &mut Runtime) {
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 16,
    });
    runtime.resources.insert(SharedTime::default());
}

/// A project on disk, opened as the editor opens one and served into a
/// runtime with a device, the asset store, the material layouts, the shared
/// samplers, the eviction, and the reserve the `loading` family stages its
/// decodes into. It holds no copy channel: the device copies are made on the
/// frame.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    service: Arc<Mutex<AssetService>>,
    store: AssetStore,
    device: FakeGpu,
    reserve: Reserve,
    runtime: Runtime,
}

impl Project {
    fn with_files(files: &[(&str, Vec<u8>)]) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().to_path_buf();
        for (rel, bytes) in files {
            write_file(&root, rel, bytes);
        }
        let service = AssetService::open_loose_files(
            &root,
            &AssetIdRegistry::load_or_unread(&khora_io::trust::FileGuard::new(
                &root,
                khora_io::trust::Trust::Project,
                khora_io::trust::Refusals::detached(),
            )),
            Arc::new(MetricsRegistry::new()),
        )
        .expect("the project opens");
        let service = Arc::new(Mutex::new(service));
        let store = AssetStore::new();
        let mut device = FakeGpu::new();
        // A modern GPU, which can view a texture in another format than its own.
        device.caps.view_formats = true;
        let reserve = Reserve::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime
            .resources
            .insert(SharedSamplers::make(&device).expect("the device makes the samplers"));
        runtime
            .resources
            .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
        runtime
            .resources
            .insert(Arc::new(Mutex::new(AssetEviction::new())));
        free_unnamed_at_once(&mut runtime);
        runtime.resources.insert(reserve.clone());
        runtime.services.insert(Arc::clone(&service));
        runtime
            .backends
            .insert(Arc::new(device.clone()) as Arc<dyn GraphicsDevice>);
        Self {
            _dir: dir,
            root,
            service,
            store,
            device,
            reserve,
            runtime,
        }
    }

    /// One frame of the systems an asset goes through: the boundary's intake,
    /// the `PreExtract` reload, resolver and residencies, and the eviction that
    /// ends the frame; each handed the tick of its last run, as the runner does.
    fn frame(&self, world: &mut World) {
        let mut deck = OutputDeck::new();
        for name in [
            "asset_intake",
            "asset_reload",
            "asset_resolver",
            "gpu_mesh_sync",
            TextureOnGpu::NAME,
            MaterialOnGpu::NAME,
            "asset_eviction",
        ] {
            let observer = Observer::DataSystem(name);
            let ctx = SystemContext {
                since: world.observer_last_seen(observer),
                resumed: world.observer_resumes(observer),
                scope: None,
            };
            let tick = world.begin_run();
            (data_system(name).run)(world, &self.runtime, &mut deck, ctx);
            world.note_observer_run(observer, tick);
            world.end_run();
        }
    }

    /// One run of the `loading` family, played by hand: the decodes the frames
    /// filed, decoded under their lease and received by the reserve.
    ///
    /// Returns how many it took.
    fn decode_filed(&self) -> usize {
        let filed = self
            .service
            .lock()
            .expect("the service")
            .decode_requests()
            .drain();
        let decoding: Arc<dyn AssetDecoding> = AssetService::decoding(&self.service);
        let mut staging = Staging::new();
        for request in &filed {
            let (decoded, lease) = decoding.decode_leased(request);
            match lease {
                Some(lease) => staging.stage_while(vec![decoded], lease),
                None => staging.stage(vec![decoded]),
            }
        }
        self.reserve.receive(staging);
        filed.len()
    }

    /// Frames, with the `loading` family's run between them, until a frame
    /// files no decode, then one more frame.
    fn settle(&self, world: &mut World) {
        for _ in 0..8 {
            self.frame(world);
            if self.decode_filed() == 0 {
                self.frame(world);
                return;
            }
        }
        panic!("the frames still file decodes after 8 frames");
    }

    /// What the editor does when the file at `rel` is saved again: the new
    /// bytes on disk, the asset announced as changed.
    fn save(&self, rel: &str, bytes: &[u8]) {
        write_file(&self.root, rel, bytes);
        self.service
            .lock()
            .expect("the service")
            .invalidate(&AssetUUID::new_v5(rel));
    }

    fn stored_mesh(&self, uuid: AssetUUID) -> Option<AssetHandle<Mesh>> {
        self.store
            .store::<Mesh>()
            .read()
            .expect("the mesh store")
            .get(&uuid)
            .cloned()
    }

    fn gpu_mesh(&self, uuid: AssetUUID) -> Option<AssetHandle<GpuMesh>> {
        self.store
            .store::<GpuMesh>()
            .read()
            .expect("the gpu mesh store")
            .get(&uuid)
            .cloned()
    }

    fn gpu_material(&self, uuid: AssetUUID) -> Option<AssetHandle<GpuMaterial>> {
        self.store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .get(&uuid)
            .cloned()
    }
}

/// Asserts no entity of `entities` carries a GPU mesh or GPU material tag.
fn assert_untagged(world: &World, entities: &[EntityId]) {
    for entity in entities {
        let tags: Vec<String> = world
            .components()
            .iter()
            .filter(|vtable| world.row(*entity, vtable.key).is_some())
            .map(|vtable| vtable.name.to_string())
            .filter(|name| name.starts_with("HandleComponent"))
            .collect();
        assert_eq!(tags, Vec::<String>::new(), "{entity:?} carries no GPU tag");
    }
}

/// **A hot reload redraws every entity without visiting them.**
///
/// Three entities name one mesh file. Once the file changes and its new
/// copy lands, the GPU copy under that uuid holds the new vertices, made once
/// for the three, and the old copy's buffers are given back. The entities
/// hold their references only: drawing by uuid, all three draw the new copy.
#[test]
fn hot_reload_redraws_every_entity_without_visiting_them() {
    let path = "meshes/shape.obj";
    let uuid = AssetUUID::new_v5(path);
    let project = Project::with_files(&[(path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    let entities: Vec<EntityId> = (0..3)
        .map(|_| world.spawn(AssetRef::<Mesh>::Asset(uuid)))
        .collect();
    project.settle(&mut world);
    let Some(first) = project.gpu_mesh(uuid) else {
        panic!("the triangle is resident");
    };

    project.save(path, QUAD_OBJ.as_bytes());
    project.settle(&mut world);

    let stored = project.stored_mesh(uuid).expect("the store holds the mesh");
    assert_eq!(stored.positions.len(), 6, "the store holds the quad");
    let vertices = stored.create_vertex_buffer();
    let Some(second) = project.gpu_mesh(uuid) else {
        panic!("the quad is resident under the same uuid");
    };
    assert_eq!(
        project.device.contents(second.vertex_buffer),
        vertices,
        "the GPU copy every entity draws holds the quad"
    );
    let writes = project.device.writes();
    assert_eq!(
        writes.iter().filter(|write| write.data == vertices).count(),
        1,
        "the quad is made resident once for the three entities"
    );
    let destroyed = project.device.destroyed_of(GpuKind::Buffer);
    assert!(
        destroyed.contains(&first.vertex_buffer.0),
        "the triangle's vertex buffer is given back: {destroyed:?}"
    );
    for entity in &entities {
        assert_eq!(
            world
                .get::<AssetRef<Mesh>>(*entity)
                .map(AssetRef::<Mesh>::uuid),
            Some(uuid),
            "{entity:?} still names the mesh"
        );
    }
    assert_untagged(&world, &entities);
}

/// **References edited away and back are drawn from a GPU copy each time.**
///
/// An inline material and a procedural mesh name their content: an edit
/// makes the new copy resident and the one nothing names is evicted.
/// Edited back, the copy the store still holds is made resident again,
/// though it does not arrive in the store again.
#[test]
fn references_edited_back_are_made_resident_again() {
    use khora_core::asset::ProceduralMeshKind;

    let project = Project::with_files(&[("meshes/shape.obj", TRIANGLE_OBJ.as_bytes().to_vec())]);
    let material = |roughness: f32| {
        AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(StandardMaterial {
            roughness,
            ..Default::default()
        })))
    };
    let cube = |side: f32| {
        AssetRef::<Mesh>::Local(ProceduralMesh::new(
            ProceduralMeshKind::Cube,
            [side, 0.0, 0.0, 0.0],
        ))
    };
    let (first_material, second_material) = (material(0.2).uuid(), material(0.8).uuid());
    let (first_mesh, second_mesh) = (cube(1.0).uuid(), cube(3.0).uuid());
    let mut world = World::new();
    let entity = world.spawn((cube(1.0), material(0.2)));
    project.settle(&mut world);
    assert!(
        project.gpu_mesh(first_mesh).is_some() && project.gpu_material(first_material).is_some(),
        "the premise: the first mesh and material are resident"
    );

    assert!(world.set_component(entity, cube(3.0)));
    assert!(world.set_component(entity, material(0.8)));
    project.settle(&mut world);
    assert!(
        project.gpu_mesh(second_mesh).is_some() && project.gpu_material(second_material).is_some(),
        "the edited mesh and material are resident"
    );
    assert!(
        project.gpu_mesh(first_mesh).is_none() && project.gpu_material(first_material).is_none(),
        "the copies nothing names are evicted"
    );

    assert!(world.set_component(entity, cube(1.0)));
    assert!(world.set_component(entity, material(0.2)));
    project.settle(&mut world);
    assert!(
        project.gpu_mesh(first_mesh).is_some(),
        "the mesh edited back is resident again"
    );
    assert!(
        project.gpu_material(first_material).is_some(),
        "the material edited back is resident again"
    );
}

/// **A repainted texture remakes, on the GPU, every material naming it.**
///
/// One entity names a `.kmat` whose base colour is the image, another an
/// inline material naming the same image. Once the image is saved larger
/// and lands, it is uploaded once, and both GPU materials are made again,
/// bound to the new image.
#[test]
fn a_repainted_texture_remakes_every_material_naming_it_on_the_gpu() {
    let image = "textures/paint.png";
    let texture = AssetUUID::new_v5(image);
    let kmat_path = "materials/painted.kmat";
    let by_asset = AssetUUID::new_v5(kmat_path);
    let mesh_path = "meshes/shape.obj";
    let mesh = AssetUUID::new_v5(mesh_path);
    let project = Project::with_files(&[
        (image, png(2)),
        (kmat_path, kmat(texture)),
        (mesh_path, TRIANGLE_OBJ.as_bytes().to_vec()),
    ]);
    let inline =
        AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(StandardMaterial {
            base_color_texture: Some(texture),
            ..Default::default()
        })));
    let inline_uuid = inline.uuid();
    let mut world = World::new();
    let entities = vec![
        world.spawn((
            AssetRef::<Mesh>::Asset(mesh),
            AssetRef::<Box<dyn Material>>::Asset(by_asset),
        )),
        world.spawn((AssetRef::<Mesh>::Asset(mesh), inline)),
    ];
    project.settle(&mut world);
    let before: Vec<AssetHandle<GpuMaterial>> = [by_asset, inline_uuid]
        .iter()
        .map(|uuid| {
            project
                .gpu_material(*uuid)
                .unwrap_or_else(|| panic!("the material {uuid:?} is resident"))
        })
        .collect();

    project.save(image, &png(5));
    project.settle(&mut world);

    let textures = project.device.made_of(GpuKind::Texture);
    let repainted: Vec<usize> = textures
        .iter()
        .filter(|made| matches!(made.object, GpuObject::Texture { size, .. } if size.width == 5))
        .map(|made| made.id)
        .collect();
    assert_eq!(
        repainted.len(),
        1,
        "the repainted image is uploaded once for both materials"
    );
    for (uuid, old) in [by_asset, inline_uuid].into_iter().zip(before) {
        let Some(new) = project.gpu_material(uuid) else {
            panic!("the material {uuid:?} is resident again");
        };
        assert_ne!(
            new.bind_group, old.bind_group,
            "the material {uuid:?} is made again"
        );
        let view = new
            .base_color_view
            .expect("the material binds its base colour texture");
        let view = project.device.find(GpuKind::TextureView, view.0);
        let object = view.expect("the device made the view").object;
        assert!(
            matches!(object, GpuObject::TextureView { texture, .. } if texture.0 == repainted[0]),
            "the material {uuid:?} binds the repainted image, not {object:?}"
        );
    }
    assert_untagged(&world, &entities);
}
