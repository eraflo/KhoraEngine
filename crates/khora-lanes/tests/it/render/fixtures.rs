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

//! The scenes and frames the render lanes' tests share, on a fake GPU.
//!
//! An IBL bake runs aside on the lane's GPU, over a pipeline system of its
//! own, so a test sees the lane's objects alone.
//!
//! A frame is what the engine hands a render lane: the `RenderWorld` on the
//! bus, stamped for the frame; the frame's `Target` and clear colour; the
//! deck holding the `ShadowFrame` when the shadows drew one; a runtime
//! holding the `AssetStore` and the `IblBaker`; and an `OutputSink` whose
//! passes open on the lane's GPU and are lent its pipeline system.

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::gpu::GpuSetup;
use khora_core::lane::cost::Cost;
use khora_core::lane::erased::{AnyLane, Erased, LaneRun, RunOutcome};
use khora_core::lane::guard::InputRefusal;
use khora_core::lane::io::{FrameId, InputSource, OutputSink, Target, TargetKey};
use khora_core::lane::level::Level;
use khora_core::lane::{ClearColor, LaneBus, OutputDeck};
use khora_core::math::{AffineTransform, Extent2D, LinearRgba, Mat4, Vec3};
use khora_core::renderer::api::command::{BindGroupId, CommandBufferId};
use khora_core::renderer::api::gpu_scene::GpuMesh;
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::api::pipeline::enums::PrimitiveTopology;
use khora_core::renderer::api::resource::{
    BufferId, IndexFormat, SamplerId, TextureFormat, TextureViewId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::api::shadow::{ShadowFrame, ShadowGpuBindings};
use khora_core::renderer::light::{DirectionalLight, LightType, PointLight, SpotLight};
use khora_core::renderer::traits::PipelineSystem;
use khora_core::sync::RwLockExt;
use khora_core::Runtime;
use khora_data::render::{
    ExtractedLight, ExtractedMesh, ExtractedView, PassDescriptor, RenderWorld, ResourceId,
    ScenePassSlot, TransparentPassSlot,
};
use khora_data::{AssetStore, IblBaker, IblSource};
use khora_lanes::render::{ForwardPlusLane, LitForwardLane, SimpleUnlitLane};
use khora_testkit::{FakeGpu, FakePipelines};

/// The one level each render lane offers.
pub const LEVEL: usize = 0;

/// The frame's colour attachment, made by the renderer, not the lane.
pub const COLOR_VIEW: TextureViewId = TextureViewId(9_000_001);
/// The frame's depth attachment, made by the renderer, not the lane.
pub const DEPTH_VIEW: TextureViewId = TextureViewId(9_000_002);

/// The colour the frame's target is cleared to.
pub const CLEAR: LinearRgba = LinearRgba {
    r: 0.25,
    g: 0.5,
    b: 0.75,
    a: 1.0,
};

/// First id of the objects a scene's materials, meshes and shadow frame hold:
/// made by the engine before the lane ran, never by the lane.
const SCENE_IDS: usize = 8_000_000;

// ─── Which lane ─────────────────────────────────────────────────────────────

/// One of the render family's three lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// `SimpleUnlitLane`, `LowPower`.
    Unlit,
    /// `LitForwardLane`, `Balanced`.
    Forward,
    /// `ForwardPlusLane`, `HighPerformance`.
    ForwardPlus,
}

/// Every lane of the family.
pub const EVERY_LANE: [Which; 3] = [Which::Unlit, Which::Forward, Which::ForwardPlus];

/// The lanes that light the scene.
pub const LIT_LANES: [Which; 2] = [Which::Forward, Which::ForwardPlus];

impl Which {
    /// A new lane of this kind, erased as its agent holds it.
    pub fn lane(self) -> Box<dyn AnyLane> {
        match self {
            Which::Unlit => Box::new(Erased::new(SimpleUnlitLane::default())),
            Which::Forward => Box::new(Erased::new(LitForwardLane::default())),
            Which::ForwardPlus => Box::new(Erased::new(ForwardPlusLane::default())),
        }
    }

    /// The binding the IBL block starts at in the lane's group-3 bind group:
    /// after the shadow bindings for the forward lane, after the Forward+
    /// light lists for Forward+.
    pub fn ibl_base(self) -> u32 {
        match self {
            Which::Unlit => panic!("the unlit lane binds no IBL"),
            Which::Forward => 4,
            Which::ForwardPlus => 8,
        }
    }
}

// ─── Scenes ─────────────────────────────────────────────────────────────────

/// A target of `width`×`height` pixels and `samples` samples, its colour in
/// `color` and its depth, when `depth` names a format, in that format.
pub fn target(
    width: u32,
    height: u32,
    color: TextureFormat,
    depth: Option<TextureFormat>,
    samples: u32,
) -> Target {
    Target {
        color: COLOR_VIEW,
        depth: depth.map(|_| DEPTH_VIEW),
        size: Extent2D { width, height },
        key: TargetKey {
            color,
            depth,
            samples,
        },
    }
}

/// The target most frames draw into: 800×600, sRGB colour, 32-bit float
/// depth, one sample.
pub fn default_target() -> Target {
    target(
        800,
        600,
        TextureFormat::Rgba8UnormSrgb,
        Some(TextureFormat::Depth32Float),
        1,
    )
}

/// The target `width`×`height`, otherwise the default one.
pub fn sized(width: u32, height: u32) -> Target {
    target(
        width,
        height,
        TextureFormat::Rgba8UnormSrgb,
        Some(TextureFormat::Depth32Float),
        1,
    )
}

/// How a mesh's material draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Surface {
    /// Alpha-blended, drawn after the sky.
    pub blend: bool,
    /// Its back faces drawn too.
    pub double_sided: bool,
    /// Drawn through a mirroring matrix (negative determinant).
    pub mirrored: bool,
}

impl Surface {
    /// An opaque, single-sided, unmirrored surface.
    pub const OPAQUE: Surface = Surface {
        blend: false,
        double_sided: false,
        mirrored: false,
    };
    /// An alpha-blended surface.
    pub const BLENDED: Surface = Surface {
        blend: true,
        double_sided: false,
        mirrored: false,
    };
}

/// What a frame hands a render lane.
pub struct Scene {
    pub render_world: RenderWorld,
    pub target: Option<Target>,
    pub clear: ClearColor,
    /// The shadow frame on the deck, when the shadows family drew one.
    pub shadow: Option<ShadowFrame>,
    /// The asset store the meshes are in, and the IBL bake.
    pub runtime: Runtime,
    assets: AssetStore,
    next_id: usize,
}

impl Scene {
    /// A scene seen from one camera at `(1, 2, 3)`, drawn into
    /// [`default_target`], holding no mesh and no light; no shadow frame; an
    /// IBL bake that has not run.
    pub fn new() -> Self {
        Self::with_baker(IblBaker::new())
    }

    /// [`Scene::new`] with `baker` as the IBL bake.
    pub fn with_baker(baker: IblBaker) -> Self {
        let assets = AssetStore::new();
        let mut runtime = Runtime::new();
        runtime.resources.insert(assets.clone());
        runtime.resources.insert(baker);
        let mut render_world = RenderWorld::new();
        render_world.views.push(ExtractedView {
            view_proj: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            position: Vec3::new(1.0, 2.0, 3.0),
        });
        Self {
            render_world,
            target: Some(default_target()),
            clear: ClearColor(CLEAR),
            shadow: None,
            runtime,
            assets,
            next_id: SCENE_IDS,
        }
    }

    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    /// The same scene with one more mesh on the GPU, its material drawing as
    /// `surface`, `k` units along the view axis.
    ///
    /// The GPU mesh and the GPU material are stored in the scene's asset
    /// store, each under a uuid of its own the extracted mesh names.
    pub fn with_mesh(mut self, surface: Surface, k: f32) -> Self {
        let uuid = AssetUUID::new();
        let gpu_mesh = AssetHandle::new(GpuMesh {
            vertex_buffer: BufferId(self.id()),
            index_buffer: BufferId(self.id()),
            index_count: 36,
            index_format: IndexFormat::Uint32,
            primitive_topology: PrimitiveTopology::TriangleList,
        });
        self.assets
            .store::<GpuMesh>()
            .write_recovered()
            .insert(uuid, gpu_mesh);
        let material = GpuMaterial {
            uniform_buffer: BufferId(self.id()),
            base_color_view: None,
            metallic_roughness_view: None,
            normal_view: None,
            emissive_view: None,
            occlusion_view: None,
            specular_view: None,
            specular_color_view: None,
            sampler: SamplerId(self.id()),
            bind_group: BindGroupId(self.id()),
            variant: ShaderVariantKey::empty(),
            double_sided: surface.double_sided,
            blend: surface.blend,
        };
        let material_uuid = AssetUUID::new();
        self.assets
            .store::<GpuMaterial>()
            .write_recovered()
            .insert(material_uuid, AssetHandle::new(material));
        let scale = if surface.mirrored {
            Vec3::new(-1.0, 1.0, 1.0)
        } else {
            Vec3::ONE
        };
        self.render_world.meshes.push(ExtractedMesh {
            transform: AffineTransform(
                Mat4::from_translation(Vec3::new(0.0, 0.0, -k)) * Mat4::from_scale(scale),
            ),
            mesh: uuid,
            material: Some(material_uuid),
            mirrored: surface.mirrored,
        });
        self
    }

    /// The same scene with `count` more opaque meshes.
    pub fn with_meshes(mut self, count: usize) -> Self {
        for k in 0..count {
            self = self.with_mesh(Surface::OPAQUE, 2.0 + k as f32);
        }
        self
    }

    fn light(mut self, light_type: LightType, count: usize) -> Self {
        for k in 0..count {
            self.render_world.lights.push(ExtractedLight {
                light_type,
                position: Vec3::new(k as f32, 5.0, 0.0),
                direction: Vec3::new(0.0, -1.0, 0.0),
                shadow_view_proj: Mat4::IDENTITY,
                shadow_atlas_index: None,
            });
        }
        self
    }

    /// The same scene with `count` more directional lights.
    pub fn with_suns(self, count: usize) -> Self {
        self.light(LightType::Directional(DirectionalLight::default()), count)
    }

    /// The same scene with `count` more point lights.
    pub fn with_lamps(self, count: usize) -> Self {
        self.light(LightType::Point(PointLight::default()), count)
    }

    /// The same scene with `count` more spot lights.
    pub fn with_spots(self, count: usize) -> Self {
        self.light(LightType::Spot(SpotLight::default()), count)
    }

    /// The same scene with no camera.
    pub fn without_a_camera(mut self) -> Self {
        self.render_world.views.clear();
        self
    }

    /// The same scene drawn into `target`.
    pub fn into_target(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    /// The same scene with the shadows family's frame on the deck, its
    /// atlases and sampler made by the engine (never by the lane).
    pub fn with_shadow_frame(mut self) -> Self {
        let bindings = ShadowGpuBindings {
            atlas_2d: TextureViewId(self.id()),
            atlas_cube: TextureViewId(self.id()),
            sampler: SamplerId(self.id()),
        };
        self.shadow = Some(ShadowFrame {
            bindings: Some(bindings),
            ..ShadowFrame::default()
        });
        self
    }

    /// The shadow frame's bindings.
    pub fn shadow_bindings(&self) -> ShadowGpuBindings {
        self.shadow
            .as_ref()
            .and_then(|frame| frame.bindings)
            .expect("the scene has a shadow frame")
    }
}

// ─── A frame ────────────────────────────────────────────────────────────────

/// A pass one record closed, as its slot held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedPass {
    pub name: &'static str,
    pub reads: Vec<ResourceId>,
    pub writes: Vec<ResourceId>,
    pub command_buffer: CommandBufferId,
}

impl ClosedPass {
    fn from(descriptor: PassDescriptor, command_buffer: CommandBufferId) -> Self {
        let PassDescriptor {
            name,
            reads,
            writes,
        } = descriptor;
        Self {
            name,
            reads,
            writes,
            command_buffer,
        }
    }
}

/// What one record gave back.
pub struct Recorded {
    /// The run as the agent sees it.
    pub run: LaneRun,
    /// The committed scene pass; `None` when the slot holds none.
    pub scene: Option<ClosedPass>,
    /// The committed transparent pass; `None` when the slot holds none.
    pub transparent: Option<ClosedPass>,
}

impl Recorded {
    /// Panics unless the lane recorded and both passes were committed: the
    /// scene pass and the transparent pass.
    pub fn recorded(&self) -> (&ClosedPass, &ClosedPass) {
        match &self.run.outcome {
            RunOutcome::Recorded(_) => {}
            other => panic!("the render lane did not record: {other:?}"),
        }
        (
            self.scene
                .as_ref()
                .expect("a recorded run closes the scene pass into its slot"),
            self.transparent
                .as_ref()
                .expect("a recorded run closes the transparent pass into its slot"),
        )
    }

    /// The refusal of a refused run; panics on any other outcome.
    pub fn refused(&self) -> InputRefusal {
        match &self.run.outcome {
            RunOutcome::Refused(refusal) => *refusal,
            other => panic!("expected the frame refused, got {other:?}"),
        }
    }
}

/// Records `frame` of `lane` over `scene`, as the agent's layer does.
pub fn record(
    lane: &mut dyn AnyLane,
    device: &FakeGpu,
    pipelines: &dyn PipelineSystem,
    frame: FrameId,
    scene: &Scene,
) -> Recorded {
    let mut bus = LaneBus::new();
    bus.set_frame(frame);
    bus.publish(scene.render_world.clone());
    let mut earlier = OutputDeck::new();
    if let Some(shadow) = &scene.shadow {
        *earlier.slot::<ShadowFrame>() = shadow.clone();
    }
    let mut deck = OutputDeck::new();
    let run = {
        let mut inputs = InputSource::new(frame, &bus, &scene.runtime)
            .with_deck(&earlier)
            .with_clear_color(scene.clear);
        if let Some(target) = scene.target {
            inputs = inputs.with_target(target);
        }
        let mut outputs = OutputSink::new(&mut deck)
            .with_device(device)
            .with_pipelines(pipelines);
        let mut gpu = GpuSetup::new(device).with_pipelines(pipelines);
        lane.run(LEVEL, &mut inputs, &mut outputs, &mut gpu)
    };
    let scene_pass = deck
        .contains::<ScenePassSlot>()
        .then(|| deck.take::<ScenePassSlot>().0)
        .flatten()
        .map(|pass| ClosedPass::from(pass.descriptor, pass.command_buffer));
    let transparent = deck
        .contains::<TransparentPassSlot>()
        .then(|| deck.take::<TransparentPassSlot>().0)
        .flatten()
        .map(|pass| ClosedPass::from(pass.descriptor, pass.command_buffer));
    Recorded {
        run,
        scene: scene_pass,
        transparent,
    }
}

/// One render lane, kept across frames, on a fake GPU.
pub struct Renderer {
    pub which: Which,
    lane: Box<dyn AnyLane>,
    pub device: FakeGpu,
    pub pipelines: FakePipelines,
    frame: u64,
}

impl Renderer {
    /// A lane of kind `which`, never run.
    pub fn new(which: Which) -> Self {
        Self {
            which,
            lane: which.lane(),
            device: FakeGpu::new(),
            pipelines: FakePipelines::default(),
            frame: 0,
        }
    }

    /// The lane's levels.
    pub fn levels(&self) -> Vec<Level> {
        self.lane.levels().to_vec()
    }

    /// An IBL bake of the procedural sky, run on the lane's device: what the
    /// `ibl_bake` `DataSystem` publishes before the lit lanes draw.
    pub fn bake(&self) -> IblBaker {
        let baker = IblBaker::new();
        self.device.aside(|| {
            baker.ensure_baked(
                &self.device,
                &FakePipelines::default(),
                Vec3::new(0.3, 1.0, 0.2),
                &IblSource::procedural(),
            )
        });
        assert!(
            baker.bindings().is_some(),
            "the bake ran and published its bindings"
        );
        baker
    }

    /// Records the next frame over `scene`.
    pub fn record(&mut self, scene: &Scene) -> Recorded {
        self.frame += 1;
        record(
            self.lane.as_mut(),
            &self.device,
            &self.pipelines,
            FrameId(self.frame),
            scene,
        )
    }

    /// What the lane quotes for every level over `scene`, without running.
    pub fn quote(&self, scene: &Scene) -> Option<Vec<Cost>> {
        let frame = FrameId(self.frame + 1);
        let mut bus = LaneBus::new();
        bus.set_frame(frame);
        bus.publish(scene.render_world.clone());
        let mut earlier = OutputDeck::new();
        if let Some(shadow) = &scene.shadow {
            *earlier.slot::<ShadowFrame>() = shadow.clone();
        }
        let mut inputs = InputSource::new(frame, &bus, &scene.runtime)
            .with_deck(&earlier)
            .with_clear_color(scene.clear);
        if let Some(target) = scene.target {
            inputs = inputs.with_target(target);
        }
        self.lane.quote(&mut inputs)
    }

    /// The lane's quote at its one level over `scene`; panics when the lane
    /// is not quoted.
    pub fn cost_of(&self, scene: &Scene) -> Cost {
        let quote = self
            .quote(scene)
            .unwrap_or_else(|| panic!("{:?} is quoted over the scene", self.which));
        quote[LEVEL]
    }

    /// Shuts the lane down on its device.
    pub fn shut_down(&mut self) {
        let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
        self.lane.shutdown(&mut gpu);
    }
}
