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

//! What a derived component and a declared one name: their references read
//! back, the registrations that find them, and a value made in code left out
//! of a save.

mod changed_rows;
mod containers;
mod declared;
mod local_sources;
mod refused_shapes;
mod registration;
mod session_only;

use std::collections::HashSet;

use khora_core::asset::font::Font;
use khora_core::asset::{
    kinds, AssetKind, AssetUUID, LocalSource, Material, NamedAsset, ProceduralMesh,
    ProceduralMeshKind, ReferenceForm,
};
use khora_core::ecs::PersistentId;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::script::{ErgonType, ScriptAsset, ScriptValue};
use khora_macros::Component;

use super::{
    declared_names_assets, declared_references, AssetReferenceRegistration, AssetReferences,
    ReferenceScan,
};
use crate::ecs::{
    AssetRef, ComponentKey, ComponentProvenance, FieldKind, Name, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, Transform, World,
};
use crate::scene::record::{Record, ReportEntry, ReportKind, VariantPayload};
use crate::scene::{
    apply, capture_world, capture_world_reporting, check_component_shapes, registration_of,
    ComponentRegistration, Identity, SceneRecord,
};

// ─── Test components ────────────────────────────────────────────────────────

/// A reference of each shape a field holds: bare, optional, listed.
#[derive(Debug, Clone, Component)]
struct Loadout {
    mesh: AssetRef<Mesh>,
    icon: Option<AssetRef<CpuTexture>>,
    fonts: Vec<AssetRef<Font>>,
}

impl Default for Loadout {
    fn default() -> Self {
        Self {
            mesh: AssetRef::Local(ProceduralMesh::unit_cube()),
            icon: None,
            fonts: Vec::new(),
        }
    }
}

/// One slot of a kit: the mesh it shows, a reference inside a struct of its own.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Slot {
    mesh: AssetRef<Mesh>,
}

/// A kit whose references sit inside the structs of a field.
#[derive(Debug, Clone, Default, Component)]
struct Kit {
    slots: Vec<Slot>,
}

/// A mesh shown and saved, and a preview the session keeps beside it.
#[derive(Debug, Clone, Component)]
struct Preview {
    shown: AssetRef<Mesh>,
    #[component(skip)]
    #[expect(
        dead_code,
        reason = "a cache only the session reads, never saved nor listed"
    )]
    cached: Option<AssetRef<Mesh>>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            shown: AssetRef::Local(ProceduralMesh::unit_cube()),
            cached: None,
        }
    }
}

/// Meshes held in the other containers a saved field can be: fixed slots,
/// a boxed spare, a pair with its scale, meshes by name.
#[derive(Debug, Clone, Component)]
struct Wardrobe {
    hooks: [AssetRef<Mesh>; 2],
    spare: Box<AssetRef<Mesh>>,
    scaled: (AssetRef<Mesh>, f32),
    by_name: std::collections::BTreeMap<String, AssetRef<Mesh>>,
}

impl Default for Wardrobe {
    fn default() -> Self {
        let cube = || AssetRef::Local(ProceduralMesh::unit_cube());
        Self {
            hooks: [cube(), cube()],
            spare: Box::new(cube()),
            scaled: (cube(), 1.0),
            by_name: std::collections::BTreeMap::new(),
        }
    }
}

/// A line of a dialogue: the mesh shown while it is said, and the lines
/// answering it, a struct holding itself.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Line {
    shown: Option<AssetRef<Mesh>>,
    replies: Vec<Line>,
}

/// A dialogue: the tree of its lines.
#[derive(Debug, Clone, Default, Component)]
struct Dialogue {
    lines: Vec<Line>,
}

/// A mesh shown, and one shown for a while: a reference paired with how long.
#[derive(Debug, Clone, Component)]
struct Cue {
    shown: AssetRef<Mesh>,
    timed: (AssetRef<Mesh>, std::time::Duration),
}

impl Default for Cue {
    fn default() -> Self {
        let cube = || AssetRef::Local(ProceduralMesh::unit_cube());
        Self {
            shown: cube(),
            timed: (cube(), std::time::Duration::ZERO),
        }
    }
}

/// What a hand holds: nothing, or a mesh, an enum of its own.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
enum Grip {
    #[default]
    Empty,
    Held(AssetRef<Mesh>),
}

/// A hand, holding what its grip holds.
#[derive(Debug, Clone, Default, Component)]
struct Hand {
    grip: Grip,
}

/// Meshes on a rack, borrowed or owned.
#[derive(Debug, Clone, Default, Component)]
struct Rack {
    meshes: std::borrow::Cow<'static, [AssetRef<Mesh>]>,
}

/// A spell, tagged by its kind's name: the mesh it summons, a shape the boot refuses.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
enum Summon {
    Mesh(AssetRef<Mesh>),
}

/// A charm, casting its summon.
#[derive(Debug, Clone, Component)]
struct Charm {
    summon: Summon,
}

impl Default for Charm {
    fn default() -> Self {
        Self {
            summon: Summon::Mesh(AssetRef::Local(ProceduralMesh::unit_cube())),
        }
    }
}

/// What a wand casts, tagged by its kind's name among its own fields, a
/// shape the boot refuses.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
enum Cast {
    #[default]
    Glow,
    Spawn {
        mesh: AssetRef<Mesh>,
    },
}

/// A wand, holding what it casts.
#[derive(Debug, Clone, Default, Component)]
struct Wand {
    cast: Cast,
}

// ─── Helpers ────────────────────────────────────────────────────────────────

/// The registration of the component `name`.
fn registered(name: &str) -> &'static ComponentRegistration {
    registration_of(name).unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// The boot's refusal of the component `name` alone, if it refuses it.
fn refusal_of(name: &str) -> Option<String> {
    check_component_shapes([registered(name)]).err()
}

/// `uuid`, named as a project asset of `kind`.
fn named(uuid: AssetUUID, kind: AssetKind) -> NamedAsset {
    NamedAsset::asset(uuid, kind)
}

/// `uuid`, named as a local source of `kind` by its content.
fn local(uuid: AssetUUID, kind: AssetKind) -> NamedAsset {
    NamedAsset {
        form: ReferenceForm::Local,
        ..NamedAsset::asset(uuid, kind)
    }
}

/// `uuid`, named as a value of `kind` made in code.
fn made(uuid: AssetUUID, kind: AssetKind) -> NamedAsset {
    NamedAsset {
        form: ReferenceForm::Made,
        ..NamedAsset::asset(uuid, kind)
    }
}

/// What `value` names, each asset once.
fn listed(value: &impl AssetReferences) -> HashSet<NamedAsset> {
    let mut out = Vec::new();
    value.references(&mut out);
    out.into_iter().collect()
}

/// A world that stores `Loadout`.
fn world() -> World {
    let mut world = World::new();
    world.register_component::<Loadout>(SemanticDomain::Render);
    world
}

/// The scan of the component `key`, if it is a holder of references.
fn component_scan(key: ComponentKey) -> Option<fn(&World, &mut Vec<NamedAsset>)> {
    AssetReferenceRegistration::holders().find_map(|registration| match registration.scan {
        ReferenceScan::Component { key: of, scan, .. } if of() == key => Some(scan),
        _ => None,
    })
}

/// What `scan` finds in `world`, each asset once.
fn scanned(scan: fn(&World, &mut Vec<NamedAsset>), world: &World) -> HashSet<NamedAsset> {
    let mut out = Vec::new();
    scan(world, &mut out);
    out.into_iter().collect()
}

/// Turns the first reference to a project asset `record` holds, at any depth,
/// into one to a value made in code; returns whether it found one.
fn made_in(record: &mut Record) -> bool {
    match record {
        Record::Variant { variant, .. } if variant == "Asset" => {
            *variant = "Made".to_owned();
            true
        }
        Record::Variant {
            payload: VariantPayload::Struct(fields),
            ..
        }
        | Record::Struct { fields, .. } => fields.iter_mut().any(|(_, value)| made_in(value)),
        Record::Map(entries) => entries.iter_mut().any(|(key, value)| match key {
            Record::Str(form) if form == "Asset" => {
                *form = "Made".to_owned();
                true
            }
            _ => made_in(value),
        }),
        Record::Some(inner)
        | Record::Newtype { value: inner, .. }
        | Record::Variant {
            payload: VariantPayload::Newtype(inner),
            ..
        } => made_in(inner),
        Record::Seq(items) => items.iter_mut().any(made_in),
        _ => false,
    }
}

/// A scene record of a world holding one authored `component`, its reference
/// to a project asset turned into one to a value made in code, as a file
/// written by hand holds it; and the entity's id.
fn made_by_hand<T: crate::ecs::Component>(component: T, name: &str) -> (SceneRecord, PersistentId) {
    let mut world = World::new();
    world.register_component::<T>(SemanticDomain::Render);
    let entity = world.spawn((Transform::identity(), component));
    let id = world.mark_authored(entity).expect("authored");
    let mut record = capture_world(&world).expect("captures");
    let turned = record.pages.iter_mut().any(|page| {
        let Some(column) = page.components.iter().position(|held| held == name) else {
            return false;
        };
        page.columns[column].iter_mut().any(|value| made_in(value))
    });
    assert!(
        turned,
        "the record holds no `{name}` naming a project asset"
    );
    (record, id)
}

/// Checks that loading `record` drops `name` from the entity `id`, reported `Dropped`.
fn assert_dropped<T: crate::ecs::Component + std::fmt::Debug>(
    record: &SceneRecord,
    id: PersistentId,
    name: &str,
) {
    let mut dst = World::new();
    dst.register_component::<T>(SemanticDomain::Render);
    let applied = apply(&mut dst, record, Identity::Keep).expect("the record loads");
    let loaded = dst.entity_with_id(id).expect("the entity loads");
    assert!(
        dst.get::<T>(loaded).is_none(),
        "a `{name}` naming a value made in code was read from a file: {:?}",
        dst.get::<T>(loaded)
    );
    assert!(
        applied.report.entries.iter().any(|entry| {
            entry.entity == Some(id)
                && entry.component.as_deref() == Some(name)
                && entry.kind == ReportKind::Dropped
        }),
        "the `{name}` dropped is not reported: {:?}",
        applied.report.entries
    );
}

/// `ty?`.
fn optional(ty: ErgonType) -> ErgonType {
    ErgonType::Optional(Box::new(ty))
}

/// Declares `Gun { Stamp? bullet; Sound? shot; int rounds; }` in `world`.
fn declare_gun(world: &mut World) -> ComponentKey {
    let fields = [
        (
            "bullet",
            optional(ErgonType::Asset(kinds::STAMP)),
            ScriptValue::Null,
        ),
        (
            "shot",
            optional(ErgonType::Asset(kinds::SOUND)),
            ScriptValue::Null,
        ),
        ("rounds", ErgonType::Int, ScriptValue::Int(0)),
    ];
    let layout = PackedLayout::typed(
        fields
            .iter()
            .map(|(name, ty, default)| PackedField {
                name: (*name).to_owned(),
                kind: FieldKind::of(ty),
                default: default.clone(),
            })
            .collect(),
        fields.iter().map(|(_, ty, _)| ty.clone()).collect(),
    )
    .expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Gun".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("`Gun` registers")
}

/// `ty[]`.
fn array(ty: ErgonType) -> ErgonType {
    ErgonType::Array(Box::new(ty))
}

/// Declares `Armory { Sound[] shots; Stamp?[] spawns; }` in `world`.
fn declare_armory(world: &mut World) -> ComponentKey {
    let types = [
        ("shots", array(ErgonType::Asset(kinds::SOUND))),
        ("spawns", array(optional(ErgonType::Asset(kinds::STAMP)))),
    ];
    let layout = PackedLayout::typed(
        types
            .iter()
            .map(|(name, ty)| PackedField {
                name: (*name).to_owned(),
                kind: FieldKind::of(ty),
                default: ScriptValue::Array(Vec::new()),
            })
            .collect(),
        types.iter().map(|(_, ty)| ty.clone()).collect(),
    )
    .expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Armory".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("`Armory` registers")
}

/// Spawns an entity holding `Gun` with the fields `fields`, the others at their defaults.
fn spawn_gun(world: &mut World, gun: ComponentKey, fields: &[(&str, ScriptValue)]) {
    let entity = world.spawn(Transform::identity());
    let value = ScriptValue::Struct(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    );
    world
        .add_runtime_component(entity, gun, &value)
        .expect("`Gun` attaches");
}
