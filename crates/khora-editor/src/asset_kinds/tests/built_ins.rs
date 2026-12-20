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

//! The engine's own kinds: what opening one does and what a drop of one
//! makes, as the editor did before the kinds declared it.

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::khora_core::asset::Material;
use khora_sdk::khora_core::asset::{kinds, AssetKind};
use khora_sdk::khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::khora_data::ecs::AssetRef;

use super::super::{editor_for, AssetKindEditor, Assign, Open, Place};
use super::{indexed_kind, queued, target};
use crate::commands::{assign_queued_assets, place_queued_assets};
use crate::tests::gltf_fixture::GltfProject;

/// A verb of a kind's editor, by its variant.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Verb {
    /// The kind has no such verb.
    None,
    Spawn,
    Instantiate,
    OpenScene,
    Attach,
    /// The kind's own function.
    Custom,
}

/// What `editor` places, as a [`Verb`].
fn place_of(editor: &AssetKindEditor) -> Verb {
    match editor.place {
        None => Verb::None,
        Some(Place::Spawn) => Verb::Spawn,
        Some(Place::Instantiate) => Verb::Instantiate,
        Some(Place::OpenScene) => Verb::OpenScene,
        Some(Place::Custom(_)) => Verb::Custom,
    }
}

/// What `editor` assigns, as a [`Verb`].
fn assign_of(editor: &AssetKindEditor) -> Verb {
    match editor.assign {
        None => Verb::None,
        Some(Assign::Attach) => Verb::Attach,
        Some(Assign::Custom(_)) => Verb::Custom,
    }
}

/// Each built-in kind with what opening it does, what a drop into the scene
/// makes, and what a drop on an entity gives it.
const BUILT_INS: [(AssetKind, Open, Verb, Verb); 9] = [
    (kinds::MESH, Open::External, Verb::Custom, Verb::None),
    (
        kinds::PREFAB,
        Open::Instantiate,
        Verb::Instantiate,
        Verb::None,
    ),
    (kinds::SCENE, Open::LoadScene, Verb::OpenScene, Verb::None),
    (kinds::MATERIAL, Open::External, Verb::None, Verb::Attach),
    (kinds::TEXTURE, Open::External, Verb::None, Verb::Custom),
    (kinds::SCRIPT, Open::Script, Verb::None, Verb::None),
    (kinds::SOUND, Open::External, Verb::None, Verb::None),
    (kinds::SHADER, Open::External, Verb::None, Verb::None),
    (kinds::FONT, Open::External, Verb::None, Verb::None),
];

/// **Each built-in kind opens and drops as before**: a mesh places itself (a
/// glTF's scene, else one mesh), a prefab is instantiated, a scene opens, a
/// material is attached, a texture gives an inline material, a script opens
/// in the script editor, and a sound, a shader or a font only opens.
#[test]
fn each_built_in_kind_opens_and_drops_as_before() {
    for (kind, open, place, assign) in BUILT_INS {
        let editor = editor_for(kind);
        assert_eq!(editor.kind, kind, "the editor found for {kind} is its own");
        assert_eq!(
            (editor.open, place_of(&editor), assign_of(&editor)),
            (open, place, assign),
            "{kind}: (open, place, assign)"
        );
    }
}

/// **Opening a script opens it in the script editor**: the script's kind
/// declares it, and no other built-in kind does.
#[test]
fn opening_a_script_opens_it_in_the_script_editor() {
    assert_eq!(editor_for(kinds::SCRIPT).open, Open::Script);
    let others: Vec<AssetKind> = (BUILT_INS.iter())
        .map(|(kind, ..)| *kind)
        .filter(|kind| *kind != kinds::SCRIPT && editor_for(*kind).open == Open::Script)
        .collect();
    assert!(others.is_empty(), "opened in the script editor: {others:?}");
}

/// **A kind with nothing to attach is not dropped**: a sound neither places
/// nor assigns, and a request to give one to an entity changes nothing.
#[test]
fn a_kind_with_nothing_to_attach_is_not_dropped() {
    const BEEP: &str = "sounds/beep.wav";
    let project = GltfProject::with("assign-a-sound", &[(BEEP, "RIFF")]);
    let beep = project.uuid(BEEP);
    assert_eq!(
        indexed_kind(&project, beep),
        Some(kinds::SOUND),
        "the premise: the index lists a sound"
    );
    let sound = editor_for(kinds::SOUND);
    assert!(
        sound.place.is_none() && sound.assign.is_none(),
        "a sound places {:?} and assigns {:?}",
        place_of(&sound),
        assign_of(&sound)
    );

    let mut world = khora_sdk::GameWorld::new();
    let entity = target(&mut world);
    let state = queued(vec![EditorRequest::AssignAsset {
        asset: beep,
        entity,
    }]);

    assign_queued_assets(Some(&project.vfs), &mut world, &state);

    assert!(
        world.get_component::<AssetRef<Mesh>>(entity).is_none()
            && world
                .get_component::<AssetRef<Box<dyn Material>>>(entity)
                .is_none(),
        "the sound gave the entity a reference"
    );
    assert_eq!(world.iter_entities().count(), 1, "the sound made an entity");
}

/// **A scene placed in the scene opens its file**, under the project's
/// `assets/`, a subfolder's included: the path asked to open is the file's.
#[test]
fn placing_a_scene_asks_to_open_its_file() {
    const HARBOUR: &str = "scenes/coast/harbour.kscene";
    let project = GltfProject::with("place-a-scene", &[(HARBOUR, "()")]);
    let harbour = project.uuid(HARBOUR);
    assert_eq!(
        indexed_kind(&project, harbour),
        Some(kinds::SCENE),
        "the premise: the index lists a scene"
    );
    let mut world = khora_sdk::GameWorld::new();
    let state = queued(vec![EditorRequest::PlaceAsset {
        asset: harbour,
        point: [0.0, 0.0, 0.0],
        parent: None,
    }]);
    state.lock().expect("the editor state").project_folder =
        Some(project.root.to_string_lossy().into_owned());

    place_queued_assets(Some(&project.vfs), &mut world, &state);

    let opened: Vec<String> = (state.lock().expect("the editor state").requests.iter())
        .filter_map(|request| match request {
            EditorRequest::OpenScene { path } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1, "one scene is asked to open: {opened:?}");
    assert_eq!(
        std::path::Path::new(&opened[0]),
        project.path(HARBOUR),
        "the scene's own file is opened"
    );
}
