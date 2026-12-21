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

//! Types holding asset references: the kinds they name.

use super::*;

/// Types holding asset references, for the traces below.
mod references {
    use khora_core::asset::font::Font;
    use khora_core::renderer::api::gpu_scene::Mesh;
    use serde::Deserialize;

    use crate::ecs::AssetRef;

    #[derive(Deserialize)]
    pub struct Slot {
        pub icon: AssetRef<Font>,
    }

    #[derive(Deserialize)]
    pub struct Kit {
        pub worn: AssetRef<Mesh>,
        pub slots: Vec<Option<Slot>>,
    }

    /// What a hand holds: nothing, or a mesh.
    #[derive(Deserialize)]
    pub enum Held {
        Nothing(u8),
        Mesh(AssetRef<Mesh>),
    }

    /// A grip: empty, or holding something, an enum inside a variant.
    #[derive(Deserialize)]
    pub enum Grip {
        Empty(u8),
        Holding(Held),
    }

    /// A count read by its shape: the tracer's placeholder is none of its forms.
    #[derive(Deserialize)]
    #[serde(untagged)]
    pub enum Loose {
        Count(u32),
    }

    /// A pick: a loose count, or a mesh.
    #[derive(Deserialize)]
    pub enum Pick {
        Loose(Loose),
        Mesh(AssetRef<Mesh>),
    }
}

/// A reference's schema names its kind and its local source's schema: the
/// fingerprint follows the local source's positional form.
#[test]
fn a_reference_names_its_kind_and_local_source_in_its_schema() {
    use khora_core::asset::ProceduralMesh;
    use khora_core::renderer::api::gpu_scene::Mesh;

    use crate::assets::SavedLocalSource;
    use crate::ecs::AssetRef;

    let schema = schema_of::<AssetRef<Mesh>>();
    let local = <ProceduralMesh as SavedLocalSource<Mesh>>::traced();
    assert!(schema.is_complete() && local.complete, "{schema}");
    assert!(
        schema
            .to_string()
            .contains(&format!("<mesh#{:016x}>", local.fingerprint)),
        "{schema}"
    );
    assert!(schema.names_assets());
}

/// A type names assets when a reference sits anywhere inside it, through
/// structs, lists and options; one holding none does not.
#[test]
fn a_type_holding_a_reference_at_any_depth_names_assets() {
    let kit = schema_of::<references::Kit>();
    assert!(kit.is_complete(), "{kit}");
    assert!(kit.names_assets(), "{kit}");
    assert!(kit.to_string().contains("<font#"), "{kit}");
    assert!(!schema_of::<Pinned>().names_assets());
}

/// A type names assets when a reference sits in the last variant of an enum
/// carried by a variant of another.
#[test]
fn a_reference_in_an_enum_inside_a_variant_names_assets() {
    let grip = schema_of::<references::Grip>();
    assert!(grip.names_assets(), "{grip}");
}

/// A type names assets when a reference sits in a variant after one whose
/// payload refuses every placeholder.
#[test]
fn a_reference_after_a_variant_the_tracer_cannot_read_names_assets() {
    let pick = schema_of::<references::Pick>();
    assert!(pick.names_assets(), "{pick}");
}

/// A value writing its own record that names no asset cannot be told apart
/// from another one: its trace is incomplete.
#[test]
fn a_value_writing_its_own_record_without_naming_its_asset_is_incomplete() {
    use crate::scene::record::OWN_RECORD_NAME;

    struct Silent;

    impl<'de> Deserialize<'de> for Silent {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Visit;
            impl<'de> serde::de::Visitor<'de> for Visit {
                type Value = Silent;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("a silent value")
                }
                fn visit_newtype_struct<D: serde::Deserializer<'de>>(
                    self,
                    deserializer: D,
                ) -> Result<Silent, D::Error> {
                    u32::deserialize(deserializer).map(|_| Silent)
                }
            }
            deserializer.deserialize_newtype_struct(OWN_RECORD_NAME, Visit)
        }
    }

    let schema = schema_of::<Silent>();
    assert!(!schema.is_complete(), "{schema}");
    assert!(!schema.names_assets());
}

/// A pick names assets through its mesh, though its loose count is read by
/// its shape: a component holding it is refused for that shape.
#[test]
fn a_reference_beside_a_shape_read_by_its_shape_still_names_assets() {
    let pick = schema_of::<references::Pick>();
    assert!(
        pick.names_assets() && pick.unsupported_shape().is_some() && !pick.is_complete(),
        "{pick}: {:?}",
        pick.unsupported_shape()
    );
}

/// Types holding a script's asset values, for the traces below.
mod script_assets {
    use khora_core::script::ScriptAsset;
    use serde::Deserialize;

    /// A script asset in an option and in each kind of enum variant.
    #[derive(Deserialize)]
    pub struct Pouch {
        pub maybe: Option<ScriptAsset>,
        pub chosen: Chosen,
        pub many: Vec<ScriptAsset>,
    }

    /// Nothing, one asset, a pair, or an asset beside a count.
    #[derive(Deserialize)]
    pub enum Chosen {
        Nothing,
        One(ScriptAsset),
        Pair(ScriptAsset, ScriptAsset),
        Counted { asset: ScriptAsset, count: u32 },
    }
}

/// **A script asset's kind traces as a string wherever it sits** — in an
/// option, in each kind of enum variant, in a list, in a script value and a
/// frozen machine — and the trace is
/// complete: no registered kind's name is written into the schema, so its
/// fingerprint does not follow which kinds a build registers.
#[test]
fn a_script_assets_kind_traces_as_a_string_wherever_it_sits() {
    use khora_core::asset::AssetKind;
    use khora_core::script::ScriptAsset;

    let one = schema_of::<ScriptAsset>();
    let pouch = schema_of::<script_assets::Pouch>();
    let frozen = schema_of::<khora_core::script::FrozenMachine>();
    let value = schema_of::<khora_core::script::ScriptValue>();
    for schema in [&one, &pouch, &frozen, &value] {
        assert!(schema.is_complete(), "{schema}");
        let text = schema.to_string();
        assert!(text.contains("kind:string"), "{text}");
        for kind in AssetKind::all() {
            assert!(
                !text.contains(&format!(":{}", kind.name())),
                "the schema writes the kind `{kind}`: {text}"
            );
        }
    }
    assert_eq!(
        one.to_string(),
        "struct khora.ScriptAsset(struct khora.ScriptAssetFields{uuid:struct khora.AssetUUID(bytes),\
         kind:string,form:enum ReferenceForm{Asset,Local,Made}})",
        "the canonical text a snapshot's fingerprint hashes"
    );
}
