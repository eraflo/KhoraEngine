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

use std::collections::HashSet;

use khora_core::asset::{kinds, NamedAsset};
use khora_core::renderer::api::command::{BindingType, TextureViewDimension};
use khora_core::Runtime;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

use super::pipelines::{equirect_layout_entries, irradiance_layout_entries};
use super::resources::FACE_BASES;
use super::*;
use crate::assets::{AssetReferenceRegistration, ReferenceScan};
use crate::ecs::AssetRef;

#[test]
fn face_bases_cover_six_faces_with_unit_axes() {
    assert_eq!(FACE_BASES.len(), 6);
    for basis in &FACE_BASES {
        let f = basis.forward;
        let mag = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
        assert!((mag - 1.0).abs() < 1e-6, "forward must be a unit axis");
    }
}

#[test]
fn unbaked_baker_has_no_bindings() {
    let baker = IblBaker::new();
    assert!(baker.bindings().is_none());
    assert!(!baker.is_baked());
}

/// A 1×1 RGBA texture: enough to stand for a loaded environment.
fn texture() -> AssetHandle<CpuTexture> {
    use khora_core::renderer::api::resource::{SampleCount, TextureDimension, TextureUsage};
    AssetHandle::new(CpuTexture {
        pixels: vec![255; 4],
        size: khora_core::math::Extent3D {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    })
}

#[test]
fn a_source_equals_itself_and_not_a_replaced_texture() {
    let uuid = AssetUUID::new_v5("test/sky.hdr");
    let first = texture();
    let source = IblSource {
        environment: Some(uuid),
        texture: Some(first.clone()),
    };

    let same = IblSource {
        environment: Some(uuid),
        texture: Some(first.clone()),
    };
    assert_eq!(source, same, "the same uuid and handle are the same source");

    let replaced = IblSource {
        environment: Some(uuid),
        texture: Some(texture()),
    };
    assert_ne!(
        source, replaced,
        "a texture replaced under the same uuid is another source"
    );

    let selected_not_loaded = IblSource {
        environment: Some(uuid),
        texture: None,
    };
    assert_ne!(
        IblSource::procedural(),
        selected_not_loaded,
        "the procedural sky is not a selected environment that never loaded"
    );
    assert_eq!(IblSource::procedural(), IblSource::default());
}

#[test]
fn an_unbaked_baker_is_baked_from_nothing() {
    let baker = IblBaker::new();
    assert!(!baker.is_baked_from(&IblSource::procedural()));
    let uuid = AssetUUID::new_v5("test/sky.hdr");
    assert!(!baker.is_baked_from(&IblSource {
        environment: Some(uuid),
        texture: Some(texture()),
    }));
}

#[test]
fn environment_wait_is_bounded() {
    // A selected-but-never-loaded environment must not stall the bake
    // forever: the lit lanes render nothing until the bindings exist.
    let baker = IblBaker::new();
    for _ in 0..MAX_ENV_WAIT_TICKS {
        assert!(baker.wait_for_environment(), "should still be waiting");
    }
    assert!(
        !baker.wait_for_environment(),
        "must give up and fall back to the procedural sky"
    );
}

#[test]
fn environment_map_defaults_to_procedural() {
    assert!(EnvironmentMap::default().texture.is_none());
    let uuid = AssetUUID::new_v5("test/env.hdr");
    assert_eq!(
        EnvironmentMap::from_asset(uuid).texture,
        Some(AssetRef::Asset(uuid))
    );
}

/// What every registered resource scan finds in `runtime`, each asset once.
fn resource_references(runtime: &Runtime) -> HashSet<NamedAsset> {
    let mut out = Vec::new();
    for registration in inventory::iter::<AssetReferenceRegistration> {
        if let ReferenceScan::Resource { scan, .. } = registration.scan {
            scan(runtime, &mut out);
        }
    }
    out.into_iter().collect()
}

/// The environment map, a resource, names its texture through its scan; a
/// map with no texture, or no map, names nothing.
#[test]
fn the_environment_map_names_its_texture() {
    let sky = AssetUUID::new_v5("textures/sky.hdr");
    let mut runtime = Runtime::new();
    runtime.resources.insert(EnvironmentMap::from_asset(sky));
    assert_eq!(
        resource_references(&runtime),
        HashSet::from([NamedAsset::asset(sky, kinds::TEXTURE)])
    );

    let mut procedural = Runtime::new();
    procedural.resources.insert(EnvironmentMap::default());
    assert!(
        resource_references(&procedural).is_empty(),
        "the procedural sky names no texture"
    );
    assert!(
        resource_references(&Runtime::new()).is_empty(),
        "no environment map names no texture"
    );
}

#[test]
fn equirect_layout_declares_2d_source_sampler_uniform() {
    // The equirect source is a 2D lat-long map, unlike the cube the
    // convolution and prefilter read at the same binding index.
    let entries = equirect_layout_entries();
    assert_eq!(entries.len(), 3);
    assert!(matches!(
        entries[0].ty,
        BindingType::Texture {
            view_dimension: TextureViewDimension::D2,
            ..
        }
    ));
}

#[test]
fn irradiance_layout_has_cube_sampler_uniform() {
    let entries = irradiance_layout_entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].binding, 0);
    assert_eq!(entries[1].binding, 1);
    assert_eq!(entries[2].binding, 2);
}

fn sky_from(texture: &AssetHandle<CpuTexture>) -> IblSource {
    IblSource {
        environment: Some(AssetUUID::new_v5("test/sky.hdr")),
        texture: Some(texture.clone()),
    }
}

#[test]
fn a_re_bake_frees_exactly_what_the_bake_it_replaces_created() {
    let gpu = FakeGpu::new();
    let pipelines = FakePipelines::default();
    let baker = IblBaker::new();
    let first = sky_from(&texture());

    baker.ensure_baked(&gpu, &pipelines, Vec3::ZERO, &first);
    let first_bake: Vec<_> = (gpu.made().iter())
        .map(|made| (made.kind(), made.id))
        .collect();
    assert!(!first_bake.is_empty());
    assert!(gpu.destroyed().is_empty(), "a first bake frees nothing");

    baker.ensure_baked(&gpu, &pipelines, Vec3::ZERO, &first);
    assert_eq!(
        gpu.made().len(),
        first_bake.len(),
        "a bake from the same source creates nothing"
    );

    let repainted = sky_from(&texture());
    baker.ensure_baked(&gpu, &pipelines, Vec3::ZERO, &repainted);
    assert!(baker.is_baked_from(&repainted));
    let mut destroyed = gpu.destroyed();
    destroyed.sort_by_key(|(_, id)| *id);
    assert_eq!(
        destroyed, first_bake,
        "every object of the replaced bake is freed once, and nothing of the new one"
    );
    let env_cube = baker
        .bindings()
        .expect("the new bake is published")
        .env_cube;
    assert!(
        !first_bake.contains(&(GpuKind::TextureView, env_cube.0)),
        "the published env cube is the new bake's"
    );
}

#[test]
fn a_bake_gives_the_environment_wait_back() {
    // The selected environment never loaded: the wait is spent and the
    // procedural sky is baked in its place.
    let gpu = FakeGpu::new();
    let pipelines = FakePipelines::default();
    let baker = IblBaker::new();
    while baker.wait_for_environment() {}
    let fallback = IblSource {
        environment: Some(AssetUUID::new_v5("test/sky.hdr")),
        texture: None,
    };

    baker.ensure_baked(&gpu, &pipelines, Vec3::ZERO, &fallback);

    assert!(baker.is_baked_from(&fallback));
    assert!(
        baker.wait_for_environment(),
        "an environment lost after this bake is waited for again"
    );
}

#[test]
fn a_bake_that_fails_frees_what_it_created() {
    let gpu = FakeGpu::new();
    // The equirect projection's shader does not compile: the bake fails
    // after its cubes, sampler, uniforms and the uploaded source exist.
    let pipelines = FakePipelines::default();
    pipelines.refuse(EQUIRECT_SHADER);
    let current = sky_from(&texture());
    let baker = IblBaker::baked_for_test(current.clone());

    baker.ensure_baked(&gpu, &pipelines, Vec3::ZERO, &sky_from(&texture()));

    assert!(baker.is_baked_from(&current), "the current bake stays");
    assert!(
        !gpu.made().is_empty(),
        "the bake created its targets before failing"
    );
    let left = gpu.alive();
    assert!(
        left.is_empty(),
        "a failed bake leaves nothing behind (the next tick bakes again): {left:?}"
    );
}
