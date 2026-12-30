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

//! A zone left holding a value no file can take: nothing of it is lost.

use std::cell::Cell;

use khora_core::asset::{ContentHasher, InlineMaterial, Material, StandardMaterial, Stored};
use khora_core::scene::SerializationGoal;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    AssetRef, ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain,
};
use khora_data::scene::record::RecordError;
use khora_data::scene::{MaterialRegistration, SaveError};
use khora_io::serialization::SerializationServiceError;
use khora_io::zones::ZoneStage;

use super::rig::{zone_of_level, Journey};
use super::saved::{assert_written, file_save, loaded, on_disk, saves_of};

const WOOD: &str = "levels/wood.kscene";

thread_local! {
    /// Whether a [`WetPaint`] refuses to be written on this thread.
    static WET: Cell<bool> = const { Cell::new(false) };
}

/// A material that cannot be written while it is wet.
#[derive(Debug, Clone)]
struct WetPaint(StandardMaterial);

impl Stored for WetPaint {}

impl Material for WetPaint {
    fn hash_content(&self, hasher: &mut ContentHasher) {
        hasher.write_str("WetPaint");
        self.0.hash_content(hasher);
    }
}

/// Returns the standard material's registration, by which the paint is written once dry.
fn standard() -> &'static MaterialRegistration {
    let mut all = inventory::iter::<MaterialRegistration>.into_iter();
    all.find(|one| one.type_name == "StandardMaterial")
        .expect("it is built in")
}

/// Returns `material` as wet paint.
fn wet(material: Box<dyn Material>) -> Box<dyn Material> {
    let standard = (*material).as_any().downcast_ref::<StandardMaterial>();
    Box::new(WetPaint(standard.expect("what it was written as").clone()))
}

fn paint_of(material: &dyn Material) -> Option<&StandardMaterial> {
    let paint = material.as_any().downcast_ref::<WetPaint>();
    paint.map(|paint| &paint.0)
}

fn check_dry() -> Result<(), RecordError> {
    let wet = WET.get();
    (!wet)
        .then_some(())
        .ok_or_else(|| RecordError("the paint is wet".to_owned()))
}

inventory::submit! {
    MaterialRegistration {
        type_name: "WetPaint",
        to_record: |material, references| {
            let paint = paint_of(material)?;
            if let Err(wet) = check_dry() {
                return Some(Err(wet));
            }
            (standard().to_record)(paint, references)
        },
        stage: |record, references| {
            let (read, said) = (standard().stage)(record, references)?;
            Ok((wet(read), said))
        },
        to_positional: |material, bytes, references| {
            let paint = paint_of(material)?;
            if let Err(wet) = check_dry() {
                return Some(Err(wet));
            }
            (standard().to_positional)(paint, bytes, references)
        },
        from_positional: |bytes, references| {
            (standard().from_positional)(bytes, references).map(wet)
        },
        traced: || (standard().traced)(),
        create_default: || wet((standard().create_default)()),
        serialize_json: |material| (standard().serialize_json)(paint_of(material)?),
        deserialize_json: |value| (standard().deserialize_json)(value).map(wet),
    }
}

/// Keeps the paint wet for as long as it lives.
struct Rain;

impl Rain {
    fn new() -> Self {
        WET.set(true);
        Self
    }
}

impl Drop for Rain {
    fn drop(&mut self) {
        WET.set(false);
    }
}

/// Declares a component nobody uses: a zone held whole does not go back in a world whose
/// components changed.
fn change_the_components(journey: &mut Journey) {
    let field = PackedField {
        name: "level".to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    };
    let declared = journey
        .world()
        .register_runtime_component(RuntimeComponentDecl {
            name: "Weather".to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::new(vec![field]).expect("a valid layout"),
        });
    declared.expect("`Weather` registers");
}

/// A wood where a tree was moved and painted, left as the paint is wet.
fn painted(rain: &Rain) -> Journey {
    let _ = rain;
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    let [moved, painted] = ["Tree 1", "Tree 2"].map(|name| journey.the(name));
    journey.walk(moved, 10.0);
    let paint = Box::new(WetPaint(StandardMaterial {
        roughness: 0.25,
        ..StandardMaterial::default()
    }));
    let paint = AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(paint));
    let world = journey.world();
    world.add_component(painted, paint).expect("new");
    journey.leave(WOOD);
    journey
}

/// Asserts the wood is as it was left.
#[track_caller]
fn assert_painted(journey: &Journey) {
    assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
    let painted = journey.the("Tree 2");
    let paint = journey
        .engine
        .world
        .get::<AssetRef<Box<dyn Material>>>(painted);
    let Some(AssetRef::Local(paint)) = paint else {
        panic!("it is painted, not {paint:?}");
    };
    let paint = paint_of(paint.material()).expect("of its own paint");
    assert_eq!(paint.roughness, 0.25);
}

/// **A zone whose sheet cannot be written is not lost**: it says why, comes back whole, and
/// is written once it can be.
#[test]
fn a_zone_whose_sheet_cannot_be_written_is_not_lost() {
    let wood = zone_of_level(WOOD);
    let rain = Rain::new();
    let mut journey = painted(&rain);
    let Some(ZoneStage::Closed { problem: Some(why) }) = journey.stage(wood) else {
        panic!("it says why, not {:?}", journey.stage(wood));
    };
    assert!(why.contains("the paint is wet"), "{why}");

    journey.arrive(WOOD);
    assert_painted(&journey);

    journey.leave(WOOD);
    drop(rain);
    change_the_components(&mut journey);
    journey.arrive(WOOD);
    assert_painted(&journey);
    journey.leave(WOOD);
    let written = Some(ZoneStage::Closed { problem: None });
    assert_eq!(journey.stage(wood), written);
    journey.arrive(WOOD);
    assert_painted(&journey);
}

/// **A zone that can come back neither whole nor from its sheet stays left**, all it holds
/// with it, and the opening says why.
#[test]
fn a_zone_that_cannot_come_back_yet_stays_left() {
    let rain = Rain::new();
    let mut journey = painted(&rain);
    change_the_components(&mut journey);

    let ticket = journey.open(WOOD);
    journey.settle();

    let outcome = journey.engine.hub().take_outcome(ticket);
    let refused = outcome.expect("it is told").expect_err("it cannot be read");
    let refused = refused.to_string();
    assert!(refused.contains("the paint is wet"), "{refused}");
    assert_eq!(journey.engine.world.entity_count(), 0);
    let stage = journey.stage(zone_of_level(WOOD));
    assert!(matches!(
        stage,
        Some(ZoneStage::Closed { problem: Some(_) })
    ));
    drop(rain);
    journey.arrive(WOOD);
    assert_painted(&journey);
}

/// **A game whose zone left cannot be written is not saved**, the zone named, and the former
/// file stands; it is saved once the zone can be.
#[test]
fn a_sheet_that_cannot_be_written_fails_the_save() {
    let rain = Rain::new();
    let mut journey = painted(&rain);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("slot.ksave");
    std::fs::write(&path, b"the former file").expect("written");
    let saves = saves_of(&journey);
    let goal = SerializationGoal::EditorInterchange;

    let ticket = file_save(&mut journey, &saves, &path, None, goal);
    saves.finish();

    let outcome = saves.take_outcome(ticket).expect("it ended");
    let refused = outcome.expect_err("the paint is wet");
    let SerializationServiceError::SaveFailed(SaveError::Zone { zone, why }) = refused else {
        panic!("the zone is named: {refused:?}");
    };
    assert_eq!(zone, zone_of_level(WOOD));
    assert!(why.contains("the paint is wet"), "{why}");
    let former = std::fs::read(&path).expect("it is there");
    assert_eq!(former, b"the former file");
    drop(rain);
    let ticket = file_save(&mut journey, &saves, &path, None, goal);
    saves.finish();
    assert_written(saves.take_outcome(ticket));
    let mut again = loaded(&journey, &on_disk(&path), None);
    again.arrive(WOOD);
    assert_painted(&again);
}
