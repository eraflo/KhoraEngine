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

//! What a running game spawns stamps from: the library and catalog the SDK
//! installs over an asset service.

use std::sync::Arc;

use crate::rig::Scratch;
use khora_core::Runtime;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::{
    capture_subtree, write_scene_file, CompactEncoding, StampCatalog, StampLibrary,
};

/// Makes a project holding one stamp, called `name`.
fn with_stamp(name: &str) -> Scratch {
    let mut world = World::new();
    let entity = world.spawn((Transform::identity(), Name::new(name)));
    world.mark_authored(entity).expect("authored");
    let record = capture_subtree(&world, entity).expect("the stamp captures");
    let file = write_scene_file(&record, &CompactEncoding).expect("the record writes");
    let path = format!("{name}.kstamp");
    Scratch::with("stamp-library", &[(path.as_str(), file.to_bytes())])
}

/// **The installed catalog holds the project's stamps**, and the library
/// reads them.
#[test]
fn installing_over_an_asset_service_publishes_its_stamps() {
    let project = with_stamp("Crate");
    let assets = project.service();
    let stamp = *khora_io::serialization::stamp_catalog(&assets.lock().expect("unpoisoned"))
        .iter()
        .next()
        .expect("the project indexes its stamp");
    let mut runtime = Runtime::default();
    runtime.services.insert(Arc::clone(&assets));

    khora_sdk::stamps::install(&mut runtime, assets);

    let catalog = runtime.resources.get::<StampCatalog>().expect("a catalog");
    assert!(catalog.holds(stamp));
    let library = runtime.resources.get::<StampLibrary>().expect("a library");
    assert!(
        library.0.stamp(stamp).is_ok(),
        "the library reads the stamp"
    );
}

/// **A runtime with a catalog already keeps it**, refreshed: what an
/// application installed itself is not replaced.
#[test]
fn installing_keeps_a_catalog_already_there() {
    let project = with_stamp("Barrel");
    let assets = project.service();
    let mut runtime = Runtime::default();
    runtime.services.insert(Arc::clone(&assets));
    let own = StampCatalog::new();
    runtime.resources.insert(own.clone());

    khora_sdk::stamps::install(&mut runtime, assets);

    assert_eq!(
        own.snapshot().len(),
        1,
        "the application's catalog was filled"
    );
}

/// **Refreshing without an asset service changes nothing.**
#[test]
fn refreshing_without_an_asset_service_changes_nothing() {
    let mut runtime = Runtime::default();
    runtime.resources.insert(StampCatalog::new());

    khora_sdk::stamps::refresh(&runtime);

    let catalog = runtime.resources.get::<StampCatalog>().expect("a catalog");
    assert!(catalog.snapshot().is_empty());
}

/// **The catalog is filled from the asset service it is given**, as the
/// library reads from it — not from whatever service the runtime happens to
/// hold: one installed over a service the runtime does not keep lists that
/// service's stamps.
#[test]
fn installing_fills_the_catalog_from_the_given_asset_service() {
    let project = with_stamp("Lamp");
    let assets = project.service();
    let stamp = *khora_io::serialization::stamp_catalog(&assets.lock().expect("unpoisoned"))
        .iter()
        .next()
        .expect("the project indexes its stamp");
    let mut runtime = Runtime::default();

    khora_sdk::stamps::install(&mut runtime, assets);

    let library = runtime.resources.get::<StampLibrary>().expect("a library");
    assert!(library.0.stamp(stamp).is_ok(), "the library reads it");
    let catalog = runtime.resources.get::<StampCatalog>().expect("a catalog");
    assert!(
        catalog.holds(stamp),
        "the library reads a stamp the catalog does not hold: every spawn of it faults"
    );
}
