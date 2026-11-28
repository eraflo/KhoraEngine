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

//! A reference inside an internally tagged enum is refused at registration.

use super::*;

/// What a spell does, tagged by its kind's name among its own fields, a
/// shape the boot refuses.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
enum Cast {
    Glow { strength: f32 },
    Spawn { mesh: AssetRef<Mesh> },
}

/// A spell, holding what it casts.
#[derive(Debug, Clone, khora_macros::Component)]
struct Spell {
    cast: Cast,
}

impl Default for Spell {
    fn default() -> Self {
        Self {
            cast: Cast::Glow { strength: 1.0 },
        }
    }
}

/// A component holding a reference inside an internally tagged enum, in any
/// of its forms, is refused at registration, the refusal naming the component
/// and the enum: serde reads that enum by its shape, which no save holds.
#[test]
fn a_component_holding_a_reference_inside_a_tagged_enum_is_refused() {
    let mut casts = vec![Cast::Glow { strength: 2.0 }];
    casts.extend(
        mesh_forms()
            .into_iter()
            .filter(|mesh| !mesh.is_made())
            .map(|mesh| Cast::Spawn { mesh }),
    );
    let registration =
        crate::scene::registration_of("Spell").expect("the derive registers `Spell`");
    let refusal = crate::scene::check_component_shapes([registration]);

    assert!(
        refusal
            .as_ref()
            .is_err_and(|refusal| refusal.contains("`Spell`")
                && refusal.contains("internally tagged enum `Cast`")),
        "a spell casting any of {casts:?} is not refused for its tagged enum: {refusal:?}"
    );
}
