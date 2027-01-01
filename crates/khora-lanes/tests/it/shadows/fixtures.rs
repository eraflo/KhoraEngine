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

//! The scenes and frames the shadows lane's tests share, on a fake GPU.
//!
//! A frame is what the engine hands the lane: the `RenderWorld` and
//! `ShadowView` on the bus, stamped for the frame, an `InputSource` over the
//! bus and a runtime holding the `AssetStore`, and an `OutputSink` whose
//! passes open on the lane's GPU.

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::gpu::GpuSetup;
use khora_core::lane::erased::{AnyLane, Erased, LaneRun, RunOutcome};
use khora_core::lane::io::{FrameId, InputSource, OutputSink};
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::math::affine_transform::AffineTransform;
use khora_core::math::{Mat4, Vec3};
use khora_core::renderer::api::command::CommandBufferId;
use khora_core::renderer::api::gpu_scene::GpuMesh;
use khora_core::renderer::api::pipeline::PrimitiveTopology;
use khora_core::renderer::api::resource::{
    BufferId, IndexFormat, TextureFormat, TextureViewDimension, TextureViewId,
};
use khora_core::renderer::api::shadow::ShadowFrame;
use khora_core::renderer::light::{DirectionalLight, LightType, PointLight};
use khora_core::sync::RwLockExt;
use khora_core::Runtime;
use khora_data::flow::{ShadowMatrices, ShadowView};
use khora_data::render::{
    ExtractedLight, ExtractedMesh, PassDescriptor, RenderWorld, ResourceId, ShadowPassSlot,
};
use khora_data::AssetStore;
use khora_lanes::shadows::ShadowsLane;
use khora_testkit::{Ask, FakeGpu, FakePipelines, GpuKind, GpuObject};

// ─── Levels ─────────────────────────────────────────────────────────────────

/// The level drawing into the smallest atlases.
pub const LOW: usize = 0;
/// The middle level.
pub const MEDIUM: usize = 1;
/// The level drawing into the largest atlases.
pub const HIGH: usize = 2;

/// Each level with the side of its 2D atlas layers and of its cube faces, in
/// texels, cheapest first.
pub const TIERS: [(usize, u32, u32); 3] = [(LOW, 512, 128), (MEDIUM, 1024, 256), (HIGH, 2048, 512)];

/// The directional and spot lights the 2D atlas holds a frame, at every level.
pub const ATLAS_LIGHTS: u32 = 4;
/// The point lights the cube atlas holds a frame, at every level.
pub const CUBE_LIGHTS: u32 = 4;

const MIB: u64 = 1024 * 1024;

/// The graphics memory each level's atlases hold, at four bytes a texel:
/// 2D layers of `side²` for four lights, cube faces of `face²` for four
/// cubes of six faces.
pub const LEVEL_MEMORY: [u64; 3] = [
    4 * MIB + 3 * MIB / 2,
    16 * MIB + 6 * MIB,
    64 * MIB + 24 * MIB,
];

// ─── The atlases ───────────────────────────────────────────────────────────

/// Returns the live depth textures of `gpu`, as `(side, array layers)`, sorted.
pub fn depth_textures(gpu: &FakeGpu) -> Vec<(u32, u32)> {
    let mut textures: Vec<(u32, u32)> = gpu
        .alive()
        .iter()
        .filter_map(|made| match &made.object {
            GpuObject::Texture { size, format, .. } if *format == TextureFormat::Depth32Float => {
                Some(*size)
            }
            _ => None,
        })
        .map(|size| {
            assert_eq!(size.width, size.height, "a shadow atlas layer is square");
            (size.width, size.depth_or_array_layers)
        })
        .collect();
    textures.sort_unstable();
    textures
}

/// Returns the live views of `gpu` made as `wanted`.
pub fn views_of(gpu: &FakeGpu, wanted: TextureViewDimension) -> Vec<TextureViewId> {
    gpu.alive_of(GpuKind::TextureView)
        .iter()
        .filter(|made| {
            matches!(&made.object, GpuObject::TextureView { dimension, .. } if *dimension == Some(wanted))
        })
        .map(|made| TextureViewId(made.id))
        .collect()
}

/// Makes `gpu` refuse the next cube atlas it is asked for, once.
pub fn refuse_a_cube_atlas(gpu: &FakeGpu) {
    let mut refused = false;
    gpu.refuse_when(move |ask| {
        let cube = matches!(
            ask,
            Ask::Make(_, GpuObject::Texture { size, .. })
                if size.depth_or_array_layers == CUBE_LIGHTS * 6
        );
        cube && !std::mem::replace(&mut refused, true)
    });
}

// ─── Scenes ─────────────────────────────────────────────────────────────────

/// A view-projection no two lights share: a translation by `k`.
pub fn view_proj(k: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(k, 0.0, 0.0))
}

/// Six view-projections, one per cube face, for the `k`-th point light.
pub fn faces(k: f32) -> [Mat4; 6] {
    std::array::from_fn(|face| view_proj(k * 10.0 + face as f32))
}

/// What the Flows publish for a frame, and the asset store the meshes are in.
pub struct Scene {
    pub render_world: RenderWorld,
    pub shadows: ShadowView,
    pub runtime: Runtime,
}

impl Scene {
    /// A scene with one mesh on the GPU, at the origin, and no light.
    pub fn new() -> Self {
        let assets = AssetStore::new();
        let uuid = AssetUUID::new();
        let gpu_mesh = AssetHandle::new(GpuMesh {
            vertex_buffer: BufferId(0),
            index_buffer: BufferId(0),
            index_count: 3,
            index_format: IndexFormat::Uint32,
            primitive_topology: PrimitiveTopology::TriangleList,
        });
        assets
            .store::<GpuMesh>()
            .write_recovered()
            .insert(uuid, gpu_mesh);
        let mut runtime = Runtime::new();
        runtime.resources.insert(assets);
        let mut render_world = RenderWorld::new();
        render_world.meshes.push(ExtractedMesh {
            transform: AffineTransform::IDENTITY,
            mesh: uuid,
            material: None,
            mirrored: false,
        });
        Self {
            render_world,
            shadows: ShadowView::default(),
            runtime,
        }
    }

    fn light(&mut self, light_type: LightType, position: Vec3, matrices: Option<ShadowMatrices>) {
        let index = self.render_world.lights.len();
        self.render_world.lights.push(ExtractedLight {
            light_type,
            position,
            direction: Vec3::new(0.0, -1.0, 0.0),
            shadow_view_proj: Mat4::IDENTITY,
            shadow_atlas_index: None,
        });
        self.shadows.light_count = self.render_world.lights.len();
        if let Some(matrices) = matrices {
            self.shadows.matrices.insert(index, matrices);
        }
    }

    /// The same scene with a shadow-casting directional light, its matrix
    /// `view_proj`.
    pub fn with_sun(mut self, view_proj: Mat4) -> Self {
        self.light(
            LightType::Directional(DirectionalLight {
                shadow_enabled: true,
                ..Default::default()
            }),
            Vec3::new(0.0, 20.0, 0.0),
            Some(ShadowMatrices::Single(view_proj)),
        );
        self
    }

    /// The same scene with a shadow-casting point light at `position`, of
    /// `range`, its six face matrices `faces`.
    pub fn with_lamp(mut self, position: Vec3, range: f32, faces: [Mat4; 6]) -> Self {
        self.light(
            LightType::Point(PointLight {
                range,
                shadow_enabled: true,
                ..Default::default()
            }),
            position,
            Some(ShadowMatrices::Cube(Box::new(faces))),
        );
        self
    }

    /// The same scene with one more mesh, the first one's, drawn through `model`.
    pub fn with_mesh(mut self, model: Mat4) -> Self {
        let mut mesh = self.render_world.meshes[0].clone();
        mesh.transform = AffineTransform(model);
        self.render_world.meshes.push(mesh);
        self
    }

    /// The same scene with a directional light casting no shadow.
    pub fn with_unshadowed_sun(mut self) -> Self {
        self.light(
            LightType::Directional(DirectionalLight::default()),
            Vec3::new(0.0, 20.0, 0.0),
            None,
        );
        self
    }
}

// ─── A frame ────────────────────────────────────────────────────────────────

/// The shadow pass one record closed, as its slot held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedPass {
    pub name: &'static str,
    pub reads: Vec<ResourceId>,
    pub writes: Vec<ResourceId>,
    pub command_buffer: CommandBufferId,
}

impl ClosedPass {
    fn from_slot(slot: ShadowPassSlot) -> Option<Self> {
        slot.0.map(|pass| {
            let PassDescriptor {
                name,
                reads,
                writes,
            } = pass.descriptor;
            Self {
                name,
                reads,
                writes,
                command_buffer: pass.command_buffer,
            }
        })
    }
}

/// What one record gave back.
pub struct Recorded {
    /// The run as the agent sees it.
    pub run: LaneRun,
    /// The committed shadow frame; `None` when nothing was committed.
    pub frame: Option<ShadowFrame>,
    /// The committed shadow pass; `None` when the slot holds none.
    pub pass: Option<ClosedPass>,
}

impl Recorded {
    /// Panics unless the lane recorded and its outputs were committed.
    pub fn recorded(&self) -> (&ShadowFrame, &ClosedPass) {
        match &self.run.outcome {
            RunOutcome::Recorded(_) => {}
            other => panic!("the shadows lane did not record: {other:?}"),
        }
        (
            self.frame
                .as_ref()
                .expect("a recorded run commits the shadow frame"),
            self.pass
                .as_ref()
                .expect("a recorded run closes the shadow pass into its slot"),
        )
    }

    /// Whether nothing at all was committed.
    pub fn committed_nothing(&self) -> bool {
        self.frame.is_none() && self.pass.is_none()
    }
}

/// One shadows lane, kept across frames, on a fake GPU.
pub struct Shadows {
    lane: Erased<ShadowsLane>,
    pub device: FakeGpu,
    pub pipelines: FakePipelines,
    frame: u64,
}

impl Shadows {
    /// A lane that never ran.
    pub fn new() -> Self {
        Self {
            lane: Erased::new(ShadowsLane::default()),
            device: FakeGpu::new(),
            pipelines: FakePipelines::default(),
            frame: 0,
        }
    }

    /// The lane, erased as its agent holds it.
    pub fn lane(&self) -> &dyn AnyLane {
        &self.lane
    }

    /// Records the next frame at `level` over `scene`.
    pub fn record(&mut self, level: usize, scene: &Scene) -> Recorded {
        self.run(level, scene, true, None)
    }

    /// Records the next frame at `level` over `scene`, its outputs opening on
    /// what `seed` holds this frame.
    pub fn record_seeded(&mut self, level: usize, scene: &Scene, seed: &OutputDeck) -> Recorded {
        self.run(level, scene, true, Some(seed))
    }

    /// Records the next frame at `level` with no `ShadowView` on the bus.
    pub fn record_without_shadow_view(&mut self, level: usize, scene: &Scene) -> Recorded {
        self.run(level, scene, false, None)
    }

    /// Shuts the lane down on its device.
    pub fn shut_down(&mut self) {
        let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
        self.lane.shutdown(&mut gpu);
    }

    fn run(
        &mut self,
        level: usize,
        scene: &Scene,
        with_view: bool,
        seed: Option<&OutputDeck>,
    ) -> Recorded {
        self.frame += 1;
        let frame = FrameId(self.frame);
        let mut bus = LaneBus::new();
        bus.set_frame(frame);
        bus.publish(scene.render_world.clone());
        if with_view {
            bus.publish(scene.shadows.clone());
        }
        let mut deck = OutputDeck::new();
        let run = {
            let mut inputs = InputSource::new(frame, &bus, &scene.runtime);
            let mut outputs = OutputSink::new(&mut deck).with_device(&self.device);
            if let Some(seed) = seed {
                outputs = outputs.with_seed(seed);
            }
            let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
            self.lane.run(level, &mut inputs, &mut outputs, &mut gpu)
        };
        Recorded {
            run,
            frame: deck.get::<ShadowFrame>().cloned(),
            pass: deck
                .contains::<ShadowPassSlot>()
                .then(|| ClosedPass::from_slot(deck.take::<ShadowPassSlot>()))
                .flatten(),
        }
    }
}
