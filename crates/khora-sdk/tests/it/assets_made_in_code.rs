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

//! A value made in code with `GameWorld::add_asset`, of any kind whose values
//! are registered, is stored as made: a mesh is drawn like an authored one,
//! saves leave it out, and it is freed once nothing names it. A value of a kind
//! with no value registered is refused, and nothing is stored.

use std::sync::{Arc, OnceLock};

use khora_sdk::khora_core::asset::font::Font;
use khora_sdk::khora_core::asset::{
    kinds, Asset, AssetKind, AssetUUID, Material, NamedAsset, NoLocalSource, Stored,
};
use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::event::Channel;
use khora_sdk::khora_core::math::{Aabb, Extent3D, Vec3, Vec4};
use khora_sdk::khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
use khora_sdk::khora_core::renderer::api::pipeline::PrimitiveTopology;
use khora_sdk::khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureFormat, TextureUsage,
};
use khora_sdk::khora_core::renderer::traits::PipelineSystem;
use khora_sdk::khora_core::renderer::GraphicsDevice;
use khora_sdk::khora_core::sync::RwLockExt;
use khora_sdk::khora_core::Runtime;
use khora_sdk::khora_data::assets::AssetValueRegistration;
use khora_sdk::khora_data::ecs::{AssetRef, World};
use khora_sdk::khora_data::flow::{Flow, RenderFlow, Selection};
use khora_sdk::khora_data::gpu::Gpu;
use khora_sdk::khora_data::residency::CopyRequest;
use khora_sdk::khora_data::scene::record::ReportKind;
use khora_sdk::khora_data::scene::{read_scene_file, StampAsset};
use khora_sdk::khora_data::ui::{UiImage, UiText};
use khora_sdk::khora_data::AssetStore;
use khora_sdk::prelude::ecs::{AudioSource, GlobalTransform, Transform};
use khora_sdk::prelude::materials::StandardMaterial;
use khora_sdk::{
    EngineCore, GameWorld, SerializationGoal, SerializationService, SoundData, UnregisteredAsset,
    UnregisteredReason,
};
use khora_testkit::{FakeGpu, FakePipelines};

use crate::game_saves::game_sheet;
use crate::render_doubles::{insert_frame_context, install_renderer, RecordingRenderer};
use crate::rig::{boot, boot_setting_up, resource, until, world, App};

/// One indexed triangle in the XY plane.
fn triangle() -> Mesh {
    let positions = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
    let bounding_box = Aabb::from_points(&positions).expect("three points bound a box");
    Mesh {
        positions,
        normals: None,
        tex_coords: None,
        tangents: None,
        colors: None,
        indices: Some(vec![0, 1, 2]),
        primitive_type: PrimitiveTopology::TriangleList,
        bounding_box,
    }
}

/// Spawns an entity drawn with a mesh made in code, and returns both.
fn draw_a_triangle(world: &mut GameWorld) -> (EntityId, AssetRef<Mesh>) {
    let mesh = world
        .add_asset(triangle())
        .expect("a mesh is a registered kind");
    let entity = world.spawn((
        Transform::identity(),
        GlobalTransform::identity(),
        mesh.clone(),
    ));
    (entity, mesh)
}

/// Returns the runtime of an engine that draws on a device, pipelines aside.
fn drawing() -> Runtime {
    let mut runtime = Runtime::new();
    insert_frame_context(&mut runtime);
    let renderer = RecordingRenderer::into_target(800, 600);
    install_renderer(&mut runtime, renderer);
    let device: Arc<dyn GraphicsDevice> = Arc::new(FakeGpu::new());
    runtime.backends.insert(device);
    runtime
}

/// Returns the runtime of an engine that draws, its GPU copies made off the frame.
fn drawing_with_pipelines() -> Runtime {
    let mut runtime = drawing();
    let pipelines: Arc<dyn PipelineSystem> = Arc::new(FakePipelines::default());
    runtime.backends.insert(pipelines);
    runtime
}

/// Runs frames until `store` holds the GPU copy of `mesh`: made off the frame, it lands at the
/// boundary of a frame after the `loading` family's run ended.
#[track_caller]
fn wait_for_the_copy(engine: &mut EngineCore<App>, store: &AssetStore, mesh: AssetUUID) {
    until(engine, "the mesh made in code to be resident", |_| {
        store.store::<GpuMesh>().read_recovered().contains(&mesh)
    });
}

/// **A mesh made in code draws, and a scene save leaves it out, said so.**
/// `add_asset` gives an `AssetRef::Made` whose mesh is in the engine's asset
/// store; once its GPU copy, made off the frame, lands, it is resident and
/// its entity is in the render view. Saving the scene reports the reference `NotSaved` on that entity,
/// and the file holds the entity without it.
#[test]
fn a_mesh_made_in_code_draws_and_is_reported_not_saved() {
    let (mut engine, (entity, mesh)) =
        boot_setting_up(App::idle(), drawing_with_pipelines(), |world, _| {
            draw_a_triangle(world)
        });
    let frame_runtime = Arc::clone(engine.runtime());
    engine.tick();

    let AssetRef::<Mesh>::Made(uuid) = mesh else {
        panic!("`add_asset` gives a reference to a mesh made in code, got {mesh:?}");
    };
    let store = resource::<AssetStore>(&frame_runtime);
    assert!(
        store.store::<Mesh>().read_recovered().contains(&uuid),
        "the mesh made in code is not in the engine's asset store"
    );
    wait_for_the_copy(&mut engine, &store, uuid);
    let world = world(&mut engine).inner_world_mut();
    let view = RenderFlow.project(world, &Selection::new(), &frame_runtime);
    assert!(
        view.meshes.iter().any(|drawn| drawn.mesh == uuid),
        "the entity drawn with a mesh made in code is missing from the render view"
    );

    let id = world
        .persistent_id(entity)
        .expect("a live entity has an identity");
    let (file, report) = SerializationService::new()
        .save_world_reporting(world, SerializationGoal::EditorInterchange)
        .unwrap_or_else(|e| panic!("the scene did not save: {e}"));
    assert!(
        report.iter().any(|entry| entry.kind == ReportKind::NotSaved
            && entry.component.as_deref() == Some("AssetRef<Mesh>")
            && entry.entity == Some(id)),
        "the save does not report the mesh made in code as not saved: {report:?}"
    );
    let record = read_scene_file(&file).expect("the saved scene reads back");
    assert!(
        record.entities.contains(&id),
        "the entity drawn with a mesh made in code is not saved"
    );
    assert!(
        !record.pages.iter().any(|page| page.rows.contains(&id)
            && page.components.iter().any(|name| name == "AssetRef<Mesh>")),
        "the saved scene holds the reference to a mesh made in code"
    );
}

/// **A mesh made in code during play is drawn once its GPU copy lands.** The
/// residency files its copy, the `loading` family makes it off the frame, and a
/// later frame's boundary lands it: within a bounded number of frames it is
/// resident and its entity is in the render view, naming it.
#[test]
fn a_mesh_made_in_code_during_play_is_drawn_once_its_copy_lands() {
    let made = Arc::new(OnceLock::new());
    let by_the_game = Arc::clone(&made);
    let game = App::idle().updating(move |world| {
        by_the_game.get_or_init(|| draw_a_triangle(world));
    });
    let mut engine = boot(game, drawing_with_pipelines());
    let frame_runtime = Arc::clone(engine.runtime());

    engine.tick();

    let (_, mesh) = made.get().expect("the first update made a mesh");
    let uuid = mesh.uuid();
    let store = resource::<AssetStore>(&frame_runtime);
    wait_for_the_copy(&mut engine, &store, uuid);
    let world = world(&mut engine).inner_world_mut();
    let view = RenderFlow.project(world, &Selection::new(), &frame_runtime);
    assert!(
        view.meshes.iter().any(|drawn| drawn.mesh == uuid),
        "the entity drawn with a mesh made in play is missing from the render view"
    );
}

/// **A game save never writes a mesh made in code.** Neither a scene entity
/// given one during play nor an entity the game made with one carries the
/// reference in the save; the entity the game made is still saved.
#[test]
fn a_mesh_made_in_code_is_left_out_of_a_game_save() {
    let mut world = GameWorld::new();
    let authored = world.spawn((Transform::identity(), GlobalTransform::identity()));
    world
        .inner_world_mut()
        .mark_authored(authored)
        .expect("a live entity is authored");
    let base = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .unwrap_or_else(|e| panic!("the scene did not save: {e}"));

    world.add_component(authored, AssetRef::<Mesh>::Made(AssetUUID::new()));
    let made = world.spawn((
        Transform::identity(),
        AssetRef::<Mesh>::Made(AssetUUID::new()),
    ));
    let save = world
        .save_game(
            AssetUUID::new(),
            &base,
            SerializationGoal::EditorInterchange,
        )
        .unwrap_or_else(|e| panic!("the game did not save: {e}"));

    let save = game_sheet(&save);
    let made_id = world
        .inner_world()
        .persistent_id(made)
        .expect("a live entity has an identity");
    assert!(
        save.sheet.drawn.entities.contains(&made_id),
        "the entity the game made is not saved"
    );
    let sheet = &save.sheet;
    let held = [&sheet.drawn, &sheet.added, &sheet.witnesses]
        .into_iter()
        .flat_map(|part| &part.pages)
        .flat_map(|page| &page.components)
        .chain(sheet.traits.iter().map(|column| &column.component))
        .any(|name| name == "AssetRef<Mesh>");
    assert!(
        !held,
        "the game save holds a reference to a mesh made in code: {sheet:?}"
    );
}

/// **Without a pipeline system the GPU copies are made on the frame.** A
/// runtime whose GPU reach is not whole files nothing for the GPU copies,
/// since nothing would make what it filed: the mesh made in code is resident
/// after the first frame, made on it, and the GPU copy channel stays empty.
#[test]
fn without_a_pipeline_system_a_mesh_is_made_on_the_frame() {
    let (mut engine, (_, mesh)) =
        boot_setting_up(App::idle(), drawing(), |world, _| draw_a_triangle(world));
    let frame_runtime = Arc::clone(engine.runtime());
    engine.tick();
    assert!(
        frame_runtime
            .look_up::<Channel<CopyRequest<Gpu>>>()
            .is_none_or(|channel| channel.is_empty()),
        "a runtime with no pipeline system filed GPU copies nothing makes"
    );

    let AssetRef::<Mesh>::Made(uuid) = mesh else {
        panic!("`add_asset` gives a reference to a mesh made in code, got {mesh:?}");
    };
    let store = resource::<AssetStore>(&frame_runtime);
    assert!(
        store.store::<GpuMesh>().read_recovered().contains(&uuid),
        "the mesh made in code was not made on the first frame"
    );
}

khora_sdk::khora_core::register_asset_kind!(
    /// A kind these tests declare and bind no value type to.
    const UNBOUND = "sdk_test_unbound_value"
);

/// A value of [`UNBOUND`], a kind no `AssetValueRegistration` binds.
struct Unbound;

impl Stored for Unbound {}

impl Asset for Unbound {
    const KIND: AssetKind = UNBOUND;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _: &mut Vec<NamedAsset>) {}
}

/// A value claiming the mesh kind, whose registered values are `Mesh`, not this type.
struct NotAMesh;

impl Stored for NotAMesh {}

impl Asset for NotAMesh {
    const KIND: AssetKind = kinds::MESH;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _: &mut Vec<NamedAsset>) {}
}

/// A 1 × 1 RGBA texture, as a decode lands it.
fn pixel() -> CpuTexture {
    CpuTexture {
        pixels: vec![255; 4],
        size: Extent3D {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    }
}

/// A tenth of a second of mono silence.
fn silence() -> SoundData {
    SoundData {
        samples: vec![0.0; 4_410],
        channels: 1,
        sample_rate: 44_100,
    }
}

/// **A value added is named as made, stored, and left out of a save.** On a
/// world no engine runs, `add_asset` gives an `AssetRef::Made` whose value is
/// in the world's own store; an entity drawn with it is saved without the
/// reference, reported `NotSaved`.
#[test]
fn a_value_added_is_named_as_made() {
    let mut world = GameWorld::new();
    let mesh = world
        .add_asset(triangle())
        .expect("a mesh is a registered kind");
    let AssetRef::<Mesh>::Made(uuid) = mesh else {
        panic!("`add_asset` gives a reference to a value made in code, got {mesh:?}");
    };
    assert!(
        world
            .assets()
            .store::<Mesh>()
            .read_recovered()
            .contains(&uuid),
        "the value added is not in the world's asset store"
    );

    let entity = world.spawn((
        Transform::identity(),
        GlobalTransform::identity(),
        mesh.clone(),
    ));
    let id = world
        .inner_world()
        .persistent_id(entity)
        .expect("a live entity has an identity");
    let (_, report) = SerializationService::new()
        .save_world_reporting(world.inner_world(), SerializationGoal::EditorInterchange)
        .unwrap_or_else(|e| panic!("the scene did not save: {e}"));
    assert!(
        report.iter().any(|entry| entry.kind == ReportKind::NotSaved
            && entry.component.as_deref() == Some("AssetRef<Mesh>")
            && entry.entity == Some(id)),
        "the save does not report the value made in code as not saved: {report:?}"
    );
}

/// **Any kind whose values are registered can be added.** A texture and a
/// sound each land in their own kind's store, under the uuid of the made
/// reference returned.
#[test]
fn any_registered_kind_can_be_added() {
    let mut world = GameWorld::new();

    let texture = world
        .add_asset(pixel())
        .expect("a texture is a registered kind");
    assert!(
        texture.is_made(),
        "a texture added is not made: {texture:?}"
    );
    assert!(
        world
            .assets()
            .store::<CpuTexture>()
            .read_recovered()
            .contains(&texture.uuid()),
        "the texture added is not in the texture store"
    );

    let sound = world
        .add_asset(silence())
        .expect("a sound is a registered kind");
    assert!(sound.is_made(), "a sound added is not made: {sound:?}");
    assert!(
        world
            .assets()
            .store::<SoundData>()
            .read_recovered()
            .contains(&sound.uuid()),
        "the sound added is not in the sound store"
    );
}

/// **A value of a kind with no stored value registered is refused.** The
/// error names the kind and the value's type, says no value of the kind is
/// registered, and the store holds nothing of it: such a value would never be freed.
#[test]
fn a_value_of_an_unregistered_kind_is_refused() {
    let mut world = GameWorld::new();

    let refused = world.add_asset(Unbound);

    match refused {
        Err(UnregisteredAsset {
            kind,
            value,
            reason,
        }) => {
            assert_eq!(kind, UNBOUND, "the error names the kind");
            assert_eq!(
                value,
                std::any::type_name::<Unbound>(),
                "the error names the value's type"
            );
            assert_eq!(
                reason,
                UnregisteredReason::NotRegistered,
                "no value of the kind is registered"
            );
        }
        Ok(made) => panic!("a value of an unregistered kind was added: {made:?}"),
    }
    assert!(
        world
            .assets()
            .store::<Unbound>()
            .read_recovered()
            .is_empty(),
        "a refused value was stored"
    );
}

/// **A value whose kind's registered values are of another type is refused.**
/// The mesh kind's values are `Mesh`: another type claiming that kind is
/// refused, naming the kind and the value's type, said to be another type than
/// the kind's, and nothing is stored.
#[test]
fn a_value_of_another_type_than_its_kind_registers_is_refused() {
    let mut world = GameWorld::new();

    let refused = world.add_asset(NotAMesh);

    match refused {
        Err(UnregisteredAsset {
            kind,
            value,
            reason,
        }) => {
            assert_eq!(kind, kinds::MESH, "the error names the kind");
            assert_eq!(
                value,
                std::any::type_name::<NotAMesh>(),
                "the error names the value's type"
            );
            assert_eq!(
                reason,
                UnregisteredReason::OtherType,
                "the kind's values are registered as another type"
            );
        }
        Ok(made) => panic!("a value of another type than its kind's was added: {made:?}"),
    }
    assert!(
        world
            .assets()
            .store::<NotAMesh>()
            .read_recovered()
            .is_empty(),
        "a refused value was stored"
    );
}

/// **The refusal of a kind with no value registered says which kind and how to register its values.**
#[test]
fn an_unregistered_asset_says_how_to_register_its_kind() {
    let value = std::any::type_name::<Unbound>();
    let message = UnregisteredAsset {
        kind: UNBOUND,
        value,
        reason: UnregisteredReason::NotRegistered,
    }
    .to_string();

    assert!(
        message.contains("`sdk_test_unbound_value`"),
        "the message does not name the kind: {message}"
    );
    assert!(
        message.contains(&format!("AssetValueRegistration::of::<{value}>()")),
        "the message does not say how to register the kind's values: {message}"
    );
}

/// **A value of another type than its kind's is not told its kind has no value.**
/// The mesh kind's values are bound to `Mesh`: the refusal of another type
/// claiming that kind neither says no value of the kind is registered nor
/// asks for a second binding of the kind, which would leave either binding
/// to be found.
#[test]
fn a_value_of_another_type_is_not_told_to_bind_its_kind_again() {
    let message = GameWorld::new()
        .add_asset(NotAMesh)
        .expect_err("a value of another type than its kind's is refused")
        .to_string();

    assert!(
        !message.contains("no stored value of kind `mesh` is registered"),
        "the refusal says the mesh kind has no value registered, though `Mesh` is: {message}"
    );
    assert!(
        !message.contains("register it with"),
        "the refusal asks for a second binding of the mesh kind: {message}"
    );
}

/// How many frames a value nothing names may take to be freed under a zero sleep.
const FRAMES_TO_FREE: usize = 10;

/// How many frames a test runs while it expects the store to keep a named value.
const FRAMES_KEPT: usize = 5;

/// **A value added stays while named, and sleeps once nothing names it.** The
/// mesh an app adds is kept frame after frame while its entity names it; once
/// the entity is despawned, the engine frees it within a few frames under the
/// zero sleep the app provides.
#[test]
fn an_added_value_sleeps_once_nothing_names_it() {
    let (mut engine, (entity, mesh)) =
        boot_setting_up(App::freeing_at_once(), Runtime::new(), |world, _| {
            draw_a_triangle(world)
        });
    let store = resource::<AssetStore>(engine.runtime());
    let stored = |store: &AssetStore| {
        store
            .store::<Mesh>()
            .read_recovered()
            .contains(&mesh.uuid())
    };
    for frame in 0..FRAMES_KEPT {
        engine.tick();
        assert!(
            stored(&store),
            "frame {frame}: the mesh its entity names is not kept"
        );
    }

    assert!(world(&mut engine).despawn(entity));
    let freed = (0..FRAMES_TO_FREE).any(|_| {
        engine.tick();
        !stored(&store)
    });
    assert!(
        freed,
        "named by nothing, the mesh added is not freed within {FRAMES_TO_FREE} frames \
         under the provided zero sleep"
    );
}

/// The pin scope a value made in code is kept under while nothing else names it.
const KEPT_SCOPE: &str = "kept";

/// A material whose base colour is the texture `texture`.
fn textured(texture: AssetUUID) -> Box<dyn Material> {
    Box::new(StandardMaterial {
        base_color_texture: Some(texture),
        ..StandardMaterial::default()
    })
}

/// A font as a game would make it, its bytes never read here.
fn made_font() -> Font {
    Font {
        name: "made".to_owned(),
        data: vec![0; 16],
    }
}

/// A stamp of no member.
fn empty_stamp() -> StampAsset {
    let file = SerializationService::new()
        .save_world(&World::new(), SerializationGoal::EditorInterchange)
        .unwrap_or_else(|e| panic!("an empty world did not save: {e}"));
    StampAsset(read_scene_file(&file).expect("an empty scene reads back"))
}

/// Returns whether `store` holds a value of `kind` under `uuid`.
fn holds(store: &AssetStore, (kind, uuid): (AssetKind, AssetUUID)) -> bool {
    let binding =
        AssetValueRegistration::of_kind(kind).expect("a built-in kind's values are bound");
    (binding.holds)(store, uuid)
}

/// What [`add_one_of_each_kind`] made: each value, by kind and uuid, and the entities naming them.
struct MadeOfEachKind {
    values: Vec<(AssetKind, AssetUUID)>,
    entities: Vec<EntityId>,
}

/// Adds to `world` a value of each built-in kind, and names each one.
///
/// A mesh and a material naming a texture are on one entity, a sound on a
/// source, a font on a text, another texture on an image, and a stamp, which
/// no component names, is pinned.
fn add_one_of_each_kind(world: &mut GameWorld) -> MadeOfEachKind {
    let added = "a built-in kind is registered";
    let texture = world.add_asset(pixel()).expect(added);
    let material = world.add_asset(textured(texture.uuid())).expect(added);
    let mesh = world.add_asset(triangle()).expect(added);
    let sound = world.add_asset(silence()).expect(added);
    let font = world.add_asset(made_font()).expect(added);
    let image = world.add_asset(pixel()).expect(added);
    let stamp = world.add_asset(empty_stamp()).expect(added);
    world.pin(KEPT_SCOPE, &stamp);
    let drawn = world.spawn((
        Transform::identity(),
        GlobalTransform::identity(),
        mesh.clone(),
        material.clone(),
    ));
    let heard = world.spawn((Transform::identity(), AudioSource::new(sound.clone())));
    let shown = world.spawn((
        UiText {
            content: "made".to_owned(),
            font: Some(font.clone()),
            size: 12.0,
            color: Vec4::ONE,
        },
        UiImage {
            texture: Some(image.clone()),
        },
    ));
    MadeOfEachKind {
        values: vec![
            (kinds::TEXTURE, texture.uuid()),
            (kinds::MATERIAL, material.uuid()),
            (kinds::MESH, mesh.uuid()),
            (kinds::SOUND, sound.uuid()),
            (kinds::FONT, font.uuid()),
            (kinds::TEXTURE, image.uuid()),
            (kinds::STAMP, stamp.uuid()),
        ],
        entities: vec![drawn, heard, shown],
    }
}

/// **A value of each kind made in code is kept while named, and freed after.**
/// A mesh, a material, the texture that material names, a sound on a source,
/// a font on a text, a texture on an image and a pinned stamp all stay frame
/// after frame; once their entities are despawned and the pin released, each
/// is freed under the app's zero sleep.
#[test]
fn a_value_of_each_kind_made_in_code_is_kept_while_named_and_freed_after() {
    let (mut engine, made) = boot_setting_up(App::freeing_at_once(), Runtime::new(), |world, _| {
        add_one_of_each_kind(world)
    });
    let store = resource::<AssetStore>(engine.runtime());
    for frame in 0..FRAMES_KEPT {
        engine.tick();
        for value in &made.values {
            assert!(
                holds(&store, *value),
                "frame {frame}: the {} made in code and named is not kept",
                value.0
            );
        }
    }

    let world = engine.game_world_mut().expect("a game world");
    for entity in &made.entities {
        assert!(world.despawn(*entity));
    }
    world.unpin(KEPT_SCOPE);
    let mut left = made.values.clone();
    for _ in 0..FRAMES_TO_FREE {
        engine.tick();
        left.retain(|value| holds(&store, *value));
    }
    assert!(
        left.is_empty(),
        "named by nothing, these values made in code are not freed within \
         {FRAMES_TO_FREE} frames under the provided zero sleep: {left:?}"
    );
}
