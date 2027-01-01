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

//! A UI image reaches the GPU through the `image_on_gpu` residency, a rect of
//! the UI atlas kept in the asset store, and reaches it again when its file
//! changes. A full page is started afresh only when it holds rects released
//! since, the rects still wanted carried onto the new page by the device; the
//! old page is destroyed at the maintenance that releases its last rect.

mod placing;
mod project;
mod rebuilding;
mod reloading;
mod texels;
mod ui_images;

use khora_core::asset::AssetHandle;
use khora_core::lane::OutputDeck;
use khora_core::math::dimension::Extent3D;
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureFormat, TextureUsage,
};
use khora_core::time::SharedTime;
use khora_core::Runtime;
use khora_data::assets::LivenessConfig;
use khora_data::ecs::{DataSystemRegistration, Observer, SystemContext, World};
use khora_testkit::{FakeGpu, Upload};

/// The side of the atlas most tests fill: it holds four [`SIDE`]-pixel
/// images, two on each of two rows.
const SMALL_ATLAS: u32 = 64;

/// The side of an image of most tests.
const SIDE: u32 = 28;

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

/// The registered data system called `name`.
fn data_system(name: &str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not registered"))
}

/// Runs the data system `name` once, as the scheduler does: handed the tick
/// of its last run, its writes stamped with this one.
fn run_system(world: &mut World, runtime: &Runtime, name: &'static str) {
    let observer = Observer::DataSystem(name);
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: world.observer_resumes(observer),
        scope: None,
    };
    let tick = world.begin_run();
    let mut deck = OutputDeck::new();
    (data_system(name).run)(world, runtime, &mut deck, ctx);
    world.note_observer_run(observer, tick);
    world.end_run();
}

/// Returns the uploads of a `width`×`height` image to `device`, in order.
fn uploads_of(device: &FakeGpu, width: u32, height: u32) -> Vec<Upload> {
    let mut uploads = device.uploads();
    uploads.retain(|upload| (upload.size.width, upload.size.height) == (width, height));
    uploads
}

/// A decoded `width`×`height` RGBA image. Its pixels are only read once the
/// atlas found it room, so an image too big for the atlas carries none.
fn decoded(width: u32, height: u32, pixels: Vec<u8>) -> AssetHandle<CpuTexture> {
    AssetHandle::new(CpuTexture {
        pixels,
        size: Extent3D {
            width,
            height,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
    })
}
