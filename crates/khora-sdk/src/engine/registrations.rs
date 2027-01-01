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

//! What the binary registers at link time about its assets and its saved values, checked once.

use khora_data::assets::{check_local_source_shapes, check_local_sources, LocalSourceRegistration};
use khora_data::scene::{
    check_component_shapes, check_material_shapes, check_save_sections, ComponentRegistration,
    MaterialRegistration, SaveSectionRegistration,
};
use khora_io::asset::{check_decoder_registrations, DecoderRegistration};

/// Checks that every asset kind has one reader, and that every saved value can be loaded.
///
/// # Panics
///
/// Panics, naming the registration, when one is refused: a build defect no frame could
/// recover from.
pub(super) fn check() {
    // Each kind's files are decoded, and their dependencies read, by one decoder: a second
    // registration would decode a file with one and read its dependencies with another.
    if let Err(refusal) = check_decoder_registrations(inventory::iter::<DecoderRegistration>) {
        panic!("the engine cannot decode its assets: {refusal}");
    }
    // Each local source is read by the variant that carries it: two under one variant would
    // read one file two ways.
    if let Err(refusal) = check_local_sources(LocalSourceRegistration::all()) {
        panic!("the engine cannot read asset references: {refusal}");
    }
    // Every saved value is read back by the shape its type declares, and known by its traced
    // form to name an asset or an entity: one that does not trace in full is refused.
    let refusal = check_component_shapes(inventory::iter::<ComponentRegistration>)
        .and_then(|()| check_material_shapes(inventory::iter::<MaterialRegistration>))
        .and_then(|()| check_local_source_shapes(LocalSourceRegistration::all()))
        .and_then(|()| check_save_sections(SaveSectionRegistration::all()));
    if let Err(refusal) = refusal {
        panic!("the engine cannot save its values: {refusal}");
    }
}
