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

//! The forms of a reference, and a field holding one saved as the component is.

use super::*;

/// Each form names one uuid: the asset's, the local source's own, the made value's.
#[test]
fn a_reference_names_the_uuid_of_its_form() {
    let asset = AssetUUID::new_v5("meshes/rock.gltf");
    let made = AssetUUID::new();
    let sphere = ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, 16.0, 16.0, 0.0]);

    assert_eq!(AssetRef::<Mesh>::Asset(asset).uuid(), asset);
    assert_eq!(AssetRef::<Mesh>::Made(made).uuid(), made);
    assert_eq!(
        AssetRef::<Mesh>::Local(sphere.clone()).uuid(),
        LocalSource::<Mesh>::uuid(&sphere)
    );
}

/// Only a value made in code is made: an asset and a local source are not.
#[test]
fn only_a_made_reference_is_made() {
    let cube = ProceduralMesh::new(ProceduralMeshKind::Cube, [1.0, 0.0, 0.0, 0.0]);

    assert!(AssetRef::<Mesh>::Made(AssetUUID::new()).is_made());
    assert!(!AssetRef::<Mesh>::Asset(AssetUUID::new()).is_made());
    assert!(!AssetRef::<Mesh>::Local(cube).is_made());
}

/// A reference held by a field is saved in the forms the component `AssetRef`
/// is saved in — record, snapshot, JSON — whatever its form, and reads back
/// from each.
#[test]
fn a_reference_field_is_saved_in_the_component_forms() {
    for mesh in mesh_forms() {
        assert_saved_as_the_component(&mesh, "AssetRef<Mesh>");
    }
    for material in material_forms() {
        assert_saved_as_the_component(&material, "AssetRef<Box<dyn Material>>");
    }
}

/// A field's record from a file — a map keyed by the form's name, as a
/// self-describing format reads it — reads back as the reference it names.
#[test]
fn a_reference_field_reads_the_record_a_file_holds() {
    use crate::scene::record::Record;

    let cube = ProceduralMesh::new(ProceduralMeshKind::Cube, [2.0, 0.0, 0.0, 0.0]);
    let from_file = Record::Map(vec![(
        Record::Str(<ProceduralMesh as LocalSource<Mesh>>::VARIANT.to_owned()),
        Record::Map(vec![
            (
                Record::Str("kind".to_owned()),
                Record::Str("Cube".to_owned()),
            ),
            (
                Record::Str("params".to_owned()),
                Record::Seq(vec![
                    Record::F32(2.0),
                    Record::F32(0.0),
                    Record::F32(0.0),
                    Record::F32(0.0),
                ]),
            ),
        ]),
    )]);
    let back: AssetRef<Mesh> =
        from_record(&from_file, &mut NoEntities).expect("a file's record reads");
    assert_eq!(back, AssetRef::Local(cube));
}
