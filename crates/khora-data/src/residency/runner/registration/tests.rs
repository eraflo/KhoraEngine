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

//! The tests of [`ResidencyRegistration`].

use super::ResidencyRegistration;
use crate::residency::{ImageOnGpu, MaterialOnGpu, MeshOnGpu, TextureOnGpu, Wanted};
use khora_core::residency::Residency;

/// The names of the residencies whose copies may be made on `name`'s.
fn depending_on(name: &str) -> Vec<&'static str> {
    let registration = ResidencyRegistration::named(name).expect("a registered residency");
    registration
        .depending_on()
        .map(|dependent| dependent.name)
        .collect()
}

/// **Only a `Dependency` residency has other residencies made on it**;
/// every residency may have its own copies made on it.
#[test]
fn depending_on_reaches_others_only_from_a_dependency_residency() {
    let on_textures = depending_on(TextureOnGpu::NAME);
    assert!(on_textures.contains(&MaterialOnGpu::NAME));
    assert!(
        on_textures.contains(&TextureOnGpu::NAME),
        "its derived forms"
    );

    assert_eq!(
        depending_on(ImageOnGpu::NAME),
        vec![ImageOnGpu::NAME],
        "a UI image sharing a texture's uuid has no material made on it"
    );
    assert_eq!(depending_on(MeshOnGpu::NAME), vec![MeshOnGpu::NAME]);
}

#[test]
fn of_off_frame_registers_the_residency_of_does() {
    let off_frame = ResidencyRegistration::of_off_frame::<MeshOnGpu>(Wanted::Named, &[]);
    let on_frame = ResidencyRegistration::of::<MeshOnGpu>(Wanted::Named, &[]);
    assert_eq!(off_frame.name, on_frame.name);
    assert_eq!(off_frame.source_kind, on_frame.source_kind);
    assert_eq!(off_frame.wanted, on_frame.wanted);
}
