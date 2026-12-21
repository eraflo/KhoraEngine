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

//! The saved forms of every saved value a whole engine links, as its boot checks them.

use khora_data::assets::{check_local_source_shapes, LocalSourceRegistration};
use khora_data::scene::{
    check_component_shapes, check_material_shapes, ComponentRegistration, MaterialRegistration,
};

/// The saved form of every component a whole engine links traces in full, so
/// the boot's check passes and a snapshot keeps each of them.
#[test]
fn every_linked_component_traces_its_saved_form_in_full() {
    let untraced: Vec<&str> = inventory::iter::<ComponentRegistration>
        .into_iter()
        .filter(|registration| !(registration.traced)().summary.complete)
        .map(|registration| registration.type_name)
        .collect();
    let refused: Vec<String> = inventory::iter::<ComponentRegistration>
        .into_iter()
        .filter_map(|registration| check_component_shapes([registration]).err())
        .collect();

    assert!(untraced.is_empty(), "{untraced:#?}");
    assert!(refused.is_empty(), "{refused:#?}");
    assert!(check_component_shapes(inventory::iter::<ComponentRegistration>).is_ok());
}

/// The saved forms of every material and local source a whole engine links
/// trace in full, so the boot's checks pass.
#[test]
fn every_linked_material_and_local_source_traces_its_saved_form_in_full() {
    let untraced_materials = inventory::iter::<MaterialRegistration>
        .into_iter()
        .filter(|registration| !(registration.traced)().complete)
        .map(|registration| registration.type_name.to_owned());
    let untraced_sources = LocalSourceRegistration::all()
        .filter(|registration| !(registration.traced)().complete)
        .map(|registration| format!("{} {}", registration.kind, registration.variant));
    let untraced: Vec<String> = untraced_materials.chain(untraced_sources).collect();
    let materials = inventory::iter::<MaterialRegistration>
        .into_iter()
        .filter_map(|registration| check_material_shapes([registration]).err());
    let sources = LocalSourceRegistration::all()
        .filter_map(|registration| check_local_source_shapes([registration]).err());
    let refused: Vec<String> = materials.chain(sources).collect();

    assert!(untraced.is_empty(), "{untraced:#?}");
    assert!(refused.is_empty(), "{refused:#?}");
    assert!(inventory::iter::<MaterialRegistration>
        .into_iter()
        .next()
        .is_some());
    assert!(LocalSourceRegistration::all().next().is_some());
}
