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

//! A project's image on disk, decoded, placed in the UI atlas, and placed again
//! once its file is saved with other pixels.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetDecoding, AssetUUID};
use khora_core::lane::{Reserve, Staging};
use khora_core::math::Vec2;
use khora_core::renderer::traits::GraphicsDevice;
use khora_core::Runtime;
use khora_data::ecs::{AssetRef, World};
use khora_data::residency::UiImageRect;
use khora_data::ui::components::{UiImage, UiTransform};
use khora_data::ui::UiImageAtlas;
use khora_data::{AssetEviction, AssetStore};
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_telemetry::MetricsRegistry;

use super::upload_log::UploadLog;
use super::{free_unnamed_at_once, run_system};

/// The image the tests show, relative to the project's assets folder.
const IMAGE: &str = "ui/badge.png";

/// The pixels a decode of [`png`] of `rgba` holds.
fn pixels(rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat(4)
}

/// A real 2×2 PNG of one colour.
fn png(rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba)))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encodes a png");
    bytes
}

fn write_image(root: &Path, bytes: &[u8]) {
    let path = root.join("assets").join(IMAGE);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("makes the folder");
    std::fs::write(path, bytes).expect("writes the image");
}

/// A project on disk whose assets hold one UI image, opened as the editor
/// opens one and served into a runtime with a device, an asset store, the UI
/// atlas, the eviction and the reserve the `loading` family stages its
/// decodes into.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    service: Arc<Mutex<AssetService>>,
    store: AssetStore,
    device: Arc<UploadLog>,
    reserve: Reserve,
    runtime: Runtime,
}

impl Project {
    fn with_image(bytes: &[u8]) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().to_path_buf();
        write_image(&root, bytes);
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
        let device = Arc::new(UploadLog::default());
        let reserve = Reserve::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(Arc::new(UiImageAtlas::new()));
        runtime
            .resources
            .insert(Arc::new(Mutex::new(AssetEviction::new())));
        free_unnamed_at_once(&mut runtime);
        runtime.resources.insert(reserve.clone());
        runtime.services.insert(Arc::clone(&service));
        runtime
            .backends
            .insert(Arc::clone(&device) as Arc<dyn GraphicsDevice>);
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

    /// One frame of the systems the image goes through: the boundary's
    /// intake of what was decoded off the frame, the `PreExtract` reload,
    /// resolver and residency, and the eviction that ends the frame.
    fn frame(&self, world: &mut World) {
        for name in [
            "asset_intake",
            "asset_reload",
            "asset_resolver",
            "image_on_gpu",
            "asset_eviction",
        ] {
            run_system(world, &self.runtime, name);
        }
    }

    /// One run of the `loading` family, played by hand: the decodes the frames
    /// filed, decoded through the service's `AssetDecoding` under their lease
    /// and received by the reserve. Returns how many it took.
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
    /// files no decode: what the frames asked for is decoded and taken in.
    fn settle(&self, world: &mut World) {
        for _ in 0..8 {
            self.frame(world);
            if self.decode_filed() == 0 {
                return;
            }
        }
        panic!("the frames still file decodes after 8 frames");
    }

    /// What the editor does when the image's file is saved again: the new
    /// bytes on disk, the asset announced as changed.
    fn save_image(&self, bytes: &[u8]) {
        write_image(&self.root, bytes);
        self.service
            .lock()
            .expect("the service")
            .invalidate(&AssetUUID::new_v5(IMAGE));
    }

    /// Whether the asset store holds a rect of the atlas for the image.
    fn placed(&self) -> bool {
        self.store
            .store::<UiImageRect>()
            .read()
            .expect("the rect store")
            .contains(&AssetUUID::new_v5(IMAGE))
    }
}

/// **An image changed on disk is uploaded again.** A UI image is uploaded
/// once it is decoded, and not again while its file stays the same; once the
/// file is saved with other pixels, the next frames upload it once more, with
/// the new pixels, and the atlas still places it.
#[test]
fn an_image_changed_on_disk_is_uploaded_again() {
    let project = Project::with_image(&png([255, 0, 0, 255]));
    let uuid = AssetUUID::new_v5(IMAGE);
    let mut world = World::new();
    world.spawn((
        UiTransform {
            pos: Vec2::new(0.0, 0.0),
            size: Vec2::new(32.0, 32.0),
            z_index: 0,
        },
        UiImage {
            texture: Some(AssetRef::Asset(uuid)),
        },
    ));

    project.settle(&mut world);
    project.frame(&mut world);
    let first = project.device.uploads_of(2, 2);
    assert_eq!(
        first.len(),
        1,
        "the image is uploaded once, and not again while its file stays the same"
    );
    assert_eq!(
        first[0].bytes,
        pixels([255, 0, 0, 255]),
        "the image's pixels"
    );
    assert!(project.placed(), "the atlas places the image");

    project.save_image(&png([0, 255, 0, 255]));
    project.settle(&mut world);
    project.frame(&mut world);
    let all = project.device.uploads_of(2, 2);
    assert_eq!(all.len(), 2, "the changed image is uploaded once more");
    assert_eq!(
        all[1].bytes,
        pixels([0, 255, 0, 255]),
        "the second upload carries the new pixels"
    );
    assert_ne!(all[0].bytes, all[1].bytes, "the file's pixels changed");
    assert!(project.placed(), "the atlas still places the image");
}

/// **An image no file gives back keeps its pixels.**
///
/// A texture the game stores itself, under a uuid no file of the project
/// holds, is named by a UI image and placed: nothing could read its pixels
/// again, so they are never shed.
#[test]
fn an_image_no_file_gives_back_keeps_its_pixels() {
    let project = Project::with_image(&png([255, 0, 0, 255]));
    let stored = AssetUUID::new_v5("stored by the game");
    project
        .store
        .store::<khora_core::renderer::api::resource::CpuTexture>()
        .write()
        .expect("the texture store")
        .insert(stored, super::decoded(2, 2, pixels([0, 0, 255, 255])));
    let mut world = World::new();
    world.spawn((
        UiTransform {
            pos: Vec2::new(0.0, 0.0),
            size: Vec2::new(32.0, 32.0),
            z_index: 0,
        },
        UiImage {
            texture: Some(AssetRef::Asset(stored)),
        },
    ));

    project.settle(&mut world);
    project.frame(&mut world);
    assert!(
        project
            .store
            .store::<UiImageRect>()
            .read()
            .expect("the rect store")
            .contains(&stored),
        "the premise: the atlas places the image"
    );

    assert!(
        project
            .store
            .store::<khora_core::renderer::api::resource::CpuTexture>()
            .read()
            .expect("the texture store")
            .contains(&stored),
        "no file gives its pixels back: they are kept"
    );
}
