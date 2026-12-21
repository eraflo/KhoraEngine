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

//! Components refused for an internally tagged variant around a reference.

use super::*;

/// A component holding a value made in code in an internally tagged newtype
/// variant is refused at registration, the refusal naming the component and
/// the enum: serde buffers that payload, so its save could not be told.
#[test]
fn a_component_holding_a_tagged_newtype_variant_is_refused() {
    let charm = Charm {
        summon: Summon::Mesh(AssetRef::Made(AssetUUID::new())),
    };
    let refusal = refusal_of("Charm");

    assert!(
        refusal
            .as_deref()
            .is_some_and(|refusal| refusal.contains("`Charm`")
                && refusal.contains("internally tagged enum `Summon`")),
        "a charm holding {:?} is not refused for its tagged enum: {refusal:?}",
        charm.summon
    );
}

/// A component holding a reference inside an internally tagged struct variant
/// is refused at registration, the refusal naming the component and the enum.
#[test]
fn a_component_holding_a_tagged_struct_variant_is_refused() {
    let wand = Wand {
        cast: Cast::Spawn {
            mesh: AssetRef::Asset(AssetUUID::new_v5("meshes/sword.gltf")),
        },
    };
    let refusal = refusal_of("Wand");

    assert!(
        refusal
            .as_deref()
            .is_some_and(|refusal| refusal.contains("`Wand`")
                && refusal.contains("internally tagged enum `Cast`")),
        "a wand holding {:?} is not refused for its tagged enum: {refusal:?}",
        wand.cast
    );
}

/// A component holding an internally tagged struct variant, among components
/// the boot accepts, makes the boot's check of them all refuse it by name.
#[test]
fn a_tagged_struct_variant_among_accepted_components_refuses_the_boot() {
    let wand = Wand {
        cast: Cast::Spawn {
            mesh: AssetRef::Asset(AssetUUID::new_v5("meshes/bolt.gltf")),
        },
    };
    let accepted = ["Loadout", "Hand"].map(registered);
    let with_wand = [
        registered("Loadout"),
        registered("Wand"),
        registered("Hand"),
    ];

    assert!(
        check_component_shapes(accepted).is_ok(),
        "a loadout and a hand are accepted"
    );
    let refusal = check_component_shapes(with_wand);
    assert!(
        refusal
            .as_ref()
            .is_err_and(|refusal| refusal.contains("`Wand`")),
        "the boot accepts a wand holding {:?}: {refusal:?}",
        wand.cast
    );
}

/// A component holding an internally tagged newtype variant is never traced in
/// full, so never snapshotted, and its registration names the enum as the
/// shape the boot refuses it for.
#[test]
fn a_tagged_newtype_variant_is_the_shape_its_component_is_refused_for() {
    let charm = Charm {
        summon: Summon::Mesh(AssetRef::Asset(AssetUUID::new_v5("meshes/idol.gltf"))),
    };
    let registration = registered("Charm");
    let summary = &(registration.traced)().summary;
    let shape = summary.unsupported.as_deref();

    assert!(
        shape.is_some_and(|shape| shape.contains("`Summon`")) && !summary.complete,
        "a charm holding {:?} names the shape {shape:?}; complete: {}",
        charm.summon,
        summary.complete
    );
}
