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

//! Tests of the walk that lists the asset references a value writes.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, LinkedList, VecDeque};

use khora_core::asset::{
    kinds, Asset, AssetKind, AssetUUID, LocalSource, NamedAsset, ProceduralMesh, ReferenceForm,
    Stored,
};
use khora_core::math::Vec3;
use khora_core::renderer::api::gpu_scene::Mesh;
use serde::Serialize;

use khora_macros::Component;

use super::ReferenceCollector;
use crate::assets::SavedLocalSource;
use crate::ecs::AssetRef;
use crate::scene::record::{
    Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry, VariantPayload,
};
use crate::scene::schema::TraceSummary;
use crate::scene::{check_component_shapes, registration_of};

/// A hum: a sound whose local source is costly to write by position.
struct Hum;

impl Stored for Hum {}

impl Asset for Hum {
    const KIND: AssetKind = kinds::SOUND;
    type LocalSource = Pitch;

    fn dependencies(&self, _: &mut Vec<NamedAsset>) {}
}

/// The pitch a hum is made from; writing it by position fails the test.
#[derive(Clone)]
struct Pitch;

impl LocalSource<Hum> for Pitch {
    const VARIANT: &'static str = "Pitch";

    fn uuid(&self) -> AssetUUID {
        AssetUUID::new_v5("pitch/hum")
    }

    fn build(&self) -> Result<Hum, String> {
        Ok(Hum)
    }
}

impl SavedLocalSource<Hum> for Pitch {
    fn to_payload(&self, _: &mut dyn ReferenceWriter) -> Result<VariantPayload, RecordError> {
        Ok(VariantPayload::Unit)
    }

    fn from_payload(
        _: &Record,
        _: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<ReportEntry>), RecordError> {
        Ok((Self, Vec::new()))
    }

    fn to_positional(
        &self,
        _: &mut Vec<u8>,
        _: &mut dyn ReferenceWriter,
    ) -> Result<(), RecordError> {
        panic!("a reference is listed without writing its local source")
    }

    fn from_positional(_: &[u8], _: &mut dyn ReferenceReader) -> Result<Self, RecordError> {
        Ok(Self)
    }

    fn traced() -> &'static TraceSummary {
        static TRACED: TraceSummary = TraceSummary {
            fingerprint: 0,
            complete: true,
            unsupported: None,
            stopped_at: None,
        };
        &TRACED
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        None
    }

    fn from_json(_: &serde_json::Value) -> Result<Self, String> {
        Ok(Self)
    }
}

/// A mesh reference to `path`, and what it names.
fn mesh(path: &str) -> (AssetRef<Mesh>, NamedAsset) {
    let uuid = AssetUUID::new_v5(path);
    (AssetRef::Asset(uuid), NamedAsset::asset(uuid, kinds::MESH))
}

/// What walking `value` lists, in order.
fn listed(value: &(impl Serialize + ?Sized)) -> Vec<NamedAsset> {
    let mut out = Vec::new();
    value
        .serialize(&mut ReferenceCollector::new(&mut out))
        .expect("the value walks");
    out
}

/// Each container names what its items name, in order; an empty one, and
/// a plain value, name nothing.
#[test]
fn a_container_names_what_its_items_name() {
    let (coat, coat_named) = mesh("meshes/coat.gltf");
    let (hat, hat_named) = mesh("meshes/hat.gltf");
    let both = vec![coat_named, hat_named];

    assert_eq!(listed(&Some(coat.clone())), vec![coat_named]);
    assert_eq!(listed(&None::<AssetRef<Mesh>>), Vec::new());
    assert_eq!(listed(&Box::new(coat.clone())), vec![coat_named]);
    assert_eq!(listed(&[coat.clone(), hat.clone()]), both);
    assert_eq!(listed(&[coat.clone(), hat.clone()][..]), both);
    assert_eq!(listed(&vec![coat.clone(), hat.clone()]), both);
    assert_eq!(listed(&VecDeque::from([coat.clone(), hat.clone()])), both);
    assert_eq!(listed(&LinkedList::from([coat.clone(), hat.clone()])), both);
    assert_eq!(
        listed(&BTreeMap::from([(1, coat.clone()), (2, hat.clone())])),
        both
    );
    assert_eq!(
        listed(&HashMap::from([("coat", coat.clone())])),
        vec![coat_named]
    );
    assert_eq!(listed(&(coat.clone(), 2.0_f32, hat.clone())), both);
    let owned = [coat.clone(), hat.clone()];
    let borrowed: Cow<'_, [AssetRef<Mesh>]> = Cow::Borrowed(&owned);
    assert_eq!(listed(&borrowed), both);
    assert_eq!(listed(&Vec::<AssetRef<Mesh>>::new()), Vec::new());
    assert_eq!(
        listed(&(
            1.5_f32,
            "rock",
            Vec3::ONE,
            AssetUUID::new_v5("meshes/rock.gltf")
        )),
        Vec::new(),
        "a plain value, a uuid outside a reference included, names nothing"
    );
}

/// Externally and adjacently tagged enums each name the reference they hold.
#[test]
fn an_externally_or_adjacently_tagged_enum_names_its_reference() {
    #[derive(Serialize)]
    enum External {
        Held(AssetRef<Mesh>),
    }
    #[derive(Serialize)]
    #[serde(tag = "kind", content = "value")]
    enum Adjacent {
        Held(AssetRef<Mesh>),
    }

    let (coat, named) = mesh("meshes/coat.gltf");
    assert_eq!(listed(&External::Held(coat.clone())), vec![named]);
    assert_eq!(listed(&Adjacent::Held(coat)), vec![named]);
}

/// The payload of an internally tagged newtype variant.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
enum Tagged {
    Held(AssetRef<Mesh>),
}

/// A pose, flattened into what holds it.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
enum Pose {
    Held { mesh: AssetRef<Mesh> },
}

/// A pose flattened beside a scale.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
struct Posed {
    #[serde(flatten)]
    pose: Pose,
    scale: f32,
}

/// A totem, holding a reference as the payload of a tagged newtype variant.
#[derive(Debug, Clone, Component)]
struct Totem {
    tagged: Tagged,
}

impl Default for Totem {
    fn default() -> Self {
        Self {
            tagged: Tagged::Held(AssetRef::Local(ProceduralMesh::unit_cube())),
        }
    }
}

/// A statue, holding a reference in a flattened struct variant.
#[derive(Debug, Clone, Component)]
struct Statue {
    posed: Posed,
}

impl Default for Statue {
    fn default() -> Self {
        Self {
            posed: Posed {
                pose: Pose::Held {
                    mesh: AssetRef::Local(ProceduralMesh::unit_cube()),
                },
                scale: 1.0,
            },
        }
    }
}

/// A component holding a reference serde would write through a serializer
/// of its own is refused at registration, naming the shape.
///
/// Serde does so for the payload of an internally tagged newtype variant
/// and for a field of a flattened struct variant.
#[test]
fn a_component_holding_a_reference_serde_writes_through_its_own_serializer_is_refused() {
    let refusal = |name: &str| {
        let registration =
            registration_of(name).unwrap_or_else(|| panic!("the derive registers `{name}`"));
        check_component_shapes([registration])
            .err()
            .unwrap_or_default()
    };
    let (tagged, posed) = (refusal("Totem"), refusal("Statue"));

    assert!(
        tagged.contains("`Totem`")
            && tagged.contains("internally tagged enum `Tagged`")
            && posed.contains("`Statue`")
            && posed.contains("`Posed`, which flattens a field"),
        "(an internally tagged newtype variant: {tagged:?}, a flattened struct variant: {posed:?})"
    );
}

/// A local source names the uuid of its content, and a made value its own,
/// each as the reference's kind.
#[test]
fn a_local_source_and_a_made_value_name_their_uuid() {
    let cube = ProceduralMesh::unit_cube();
    let made = AssetUUID::new();
    let named = |uuid, form| NamedAsset {
        form,
        ..NamedAsset::asset(uuid, kinds::MESH)
    };

    assert_eq!(
        listed(&vec![
            AssetRef::<Mesh>::Local(cube.clone()),
            AssetRef::Made(made)
        ]),
        vec![
            named(LocalSource::<Mesh>::uuid(&cube), ReferenceForm::Local),
            named(made, ReferenceForm::Made)
        ]
    );
}

/// A local source is listed by its uuid alone: its positional form is
/// never written.
#[test]
fn a_local_source_is_listed_without_writing_it() {
    assert_eq!(
        listed(&AssetRef::<Hum>::Local(Pitch)),
        vec![NamedAsset {
            form: ReferenceForm::Local,
            ..NamedAsset::asset(AssetUUID::new_v5("pitch/hum"), kinds::SOUND)
        }]
    );
}

/// Each form of a reference is listed with its form: a project asset, a
/// local source by its content, a value made in code.
#[test]
fn a_reference_form_is_listed_with_its_reference() {
    let rock = AssetUUID::new_v5("meshes/rock.gltf");
    let cube = ProceduralMesh::unit_cube();
    let made = AssetUUID::new();

    let forms: Vec<(AssetUUID, ReferenceForm)> = listed(&vec![
        AssetRef::<Mesh>::Asset(rock),
        AssetRef::Local(cube.clone()),
        AssetRef::Made(made),
    ])
    .into_iter()
    .map(|named| (named.uuid, named.form))
    .collect();

    assert_eq!(
        forms,
        vec![
            (rock, ReferenceForm::Asset),
            (LocalSource::<Mesh>::uuid(&cube), ReferenceForm::Local),
            (made, ReferenceForm::Made),
        ],
        "each reference is listed with the form naming it"
    );
}
