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

//! What the editor's panels ask of the editor app, queued on its state.

use super::{AssetFileOp, MenuAction, SpawnShape, StampApplyScope, Transport, TrustAnswer};
use crate::asset::AssetUUID;
use crate::ecs::entity::EntityId;
use crate::problems::Problem;

/// A request a panel queues on [`EditorState::requests`](super::EditorState::requests)
/// for the app to carry out.
///
/// Each kind has one consumer, which takes its own kinds and leaves the
/// others queued, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorRequest {
    /// A command of the menus, the command palette or a shortcut.
    Menu(MenuAction),
    /// Play, Pause or Stop.
    Transport(Transport),
    /// Shows or hides the scene's meshes as edge lines.
    ToggleWireframe,
    /// The user's answer about trusting a project.
    Trust(TrustAnswer),
    /// Opens the confirmation of trusting the open project.
    ConfirmTrust,
    /// Spawns a new entity.
    Spawn(SpawnShape),
    /// Despawns one entity.
    DeleteEntity {
        /// The entity to despawn.
        entity: EntityId,
    },
    /// Duplicates one entity and its children.
    DuplicateEntity {
        /// The entity to copy.
        entity: EntityId,
    },
    /// Moves an entity under another parent.
    Reparent {
        /// The entity to move.
        child: EntityId,
        /// Its new parent, `None` for the scene's root.
        parent: Option<EntityId>,
    },
    /// Adds a component to an entity, by its registered name.
    AddComponent {
        /// The entity to add it to.
        entity: EntityId,
        /// The component's registered type name, such as `"Camera"`.
        type_name: String,
    },
    /// Brings an entity's whole imprint back to its stamp's values.
    RevertToStamp {
        /// Any member of the imprint.
        entity: EntityId,
    },
    /// Writes an override of the inspected entity into its stamp.
    ApplyToStamp {
        /// The entity whose override is applied.
        entity: EntityId,
        /// What of it is applied.
        scope: StampApplyScope,
    },
    /// Saves an entity as a `.kstamp`, asking for the file through a dialog.
    SaveAsStamp {
        /// The entity to save.
        entity: EntityId,
    },
    /// Saves an entity's inline material as `assets/materials/<name>.kmat`.
    SaveAsMaterial {
        /// The entity whose material is saved; it then references the file.
        entity: EntityId,
        /// The file's stem.
        name: String,
    },
    /// Reports what the last load of the open scene adapted, as the `Load` problems.
    ///
    /// An empty list clears them (a new scene). The list is the editor
    /// state's `load_problems`: the last one asked replaces every other.
    ReportLoadProblems {
        /// The problems the load found.
        problems: Vec<Problem>,
    },
    /// Reports what the last save of a scene or a stamp left out, as the `Save` problems.
    ///
    /// An empty list clears them (a save that left nothing out).
    ReportSaveProblems {
        /// The problems the save found.
        problems: Vec<Problem>,
    },
    /// Opens a scene file, prepared off the frame.
    OpenScene {
        /// The scene file's absolute path.
        path: String,
    },
    /// Spawns a stamp as a linked imprint.
    ///
    /// A `.kstamp`, a glTF scene sub-asset, or a glTF file standing for its
    /// default scene.
    SpawnStamp {
        /// The stamp's identity.
        stamp: AssetUUID,
        /// The entity to parent the imprint's root under, `None` for the scene's root.
        parent: Option<EntityId>,
    },
    /// Saves an entity as a `.kstamp` at a path chosen beforehand, with no dialog.
    SaveAsStampAt {
        /// The entity whose subtree is saved.
        entity: EntityId,
        /// The file's forward-slash path under `<project>/assets/`.
        ///
        /// A path ending in `/` takes the entity's name as its file stem.
        path: String,
    },
    /// Places an asset dropped into the scene, as its kind's editor says.
    ///
    /// A mesh spawns, a stamp is instantiated, a scene opens: whatever the
    /// kind's place verb makes, at a point, under a parent.
    PlaceAsset {
        /// The asset's identity.
        asset: AssetUUID,
        /// Where it lands, in world space.
        point: [f32; 3],
        /// The entity to parent what it makes under, `None` for the scene's root.
        parent: Option<EntityId>,
    },
    /// Gives an entity an asset dropped on it, as its kind's editor says.
    AssignAsset {
        /// The asset's identity.
        asset: AssetUUID,
        /// The entity it is given to.
        entity: EntityId,
    },
    /// Shows an asset in the asset browser: its folder opened, its tile selected and inspected.
    RevealAsset {
        /// The asset's forward-slash path under `assets/`.
        path: String,
    },
    /// Releases a quarantined asset, so that it is read again.
    ReleaseAsset {
        /// The asset's forward-slash path under `assets/`.
        path: String,
    },
    /// A file operation on the project's assets.
    AssetFile(AssetFileOp),
}

impl EditorRequest {
    /// Returns whether the request names something of the project open, and so means nothing once that project is let go.
    ///
    /// An entity of its scene, one of its assets, a problem of either, or the
    /// project itself (trusting it). A menu command, Play, a spawn or a scene
    /// file to open act on whatever is open when they run.
    pub fn names_the_project(&self) -> bool {
        match self {
            Self::Menu(_)
            | Self::Transport(_)
            | Self::ToggleWireframe
            | Self::Spawn(_)
            | Self::OpenScene { .. } => false,
            Self::Trust(answer) => *answer == TrustAnswer::TrustProject,
            Self::ConfirmTrust
            | Self::DeleteEntity { .. }
            | Self::DuplicateEntity { .. }
            | Self::Reparent { .. }
            | Self::AddComponent { .. }
            | Self::RevertToStamp { .. }
            | Self::ApplyToStamp { .. }
            | Self::SaveAsStamp { .. }
            | Self::SaveAsMaterial { .. }
            | Self::ReportLoadProblems { .. }
            | Self::ReportSaveProblems { .. }
            | Self::SpawnStamp { .. }
            | Self::SaveAsStampAt { .. }
            | Self::PlaceAsset { .. }
            | Self::AssignAsset { .. }
            | Self::RevealAsset { .. }
            | Self::ReleaseAsset { .. }
            | Self::AssetFile(_) => true,
        }
    }

    /// Returns whether the request is made of the entities shown, and so means nothing once the world went back to an earlier moment.
    ///
    /// One that names an entity, that makes one, or that acts on the selection.
    pub fn is_made_of_the_world(&self) -> bool {
        match self {
            Self::Menu(action) => matches!(action, MenuAction::Delete | MenuAction::SpawnEmpty),
            Self::Spawn(_)
            | Self::DeleteEntity { .. }
            | Self::DuplicateEntity { .. }
            | Self::Reparent { .. }
            | Self::AddComponent { .. }
            | Self::RevertToStamp { .. }
            | Self::ApplyToStamp { .. }
            | Self::SaveAsStamp { .. }
            | Self::SaveAsMaterial { .. }
            | Self::SpawnStamp { .. }
            | Self::SaveAsStampAt { .. }
            | Self::PlaceAsset { .. }
            | Self::AssignAsset { .. } => true,
            Self::Transport(_)
            | Self::ToggleWireframe
            | Self::Trust(_)
            | Self::ConfirmTrust
            | Self::ReportLoadProblems { .. }
            | Self::ReportSaveProblems { .. }
            | Self::OpenScene { .. }
            | Self::RevealAsset { .. }
            | Self::ReleaseAsset { .. }
            | Self::AssetFile(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EditorRequest;
    use crate::ecs::entity::EntityId;
    use crate::ui::editor::{MenuAction, TrustAnswer};

    /// An entity, a problem or the project open is named; a menu command or the answer to a project waiting is not.
    #[test]
    fn what_names_the_project_open_is_told_apart() {
        let entity = EntityId {
            index: 0,
            generation: 0,
        };
        assert!(EditorRequest::DeleteEntity { entity }.names_the_project());
        assert!(EditorRequest::ReportSaveProblems {
            problems: Vec::new()
        }
        .names_the_project());
        assert!(EditorRequest::Trust(TrustAnswer::TrustProject).names_the_project());
        assert!(!EditorRequest::Trust(TrustAnswer::TrustOpen).names_the_project());
        assert!(!EditorRequest::Menu(MenuAction::Save).names_the_project());
        assert!(!EditorRequest::OpenScene {
            path: "level.kscene".to_owned()
        }
        .names_the_project());
    }

    /// A save, a scene to open or a file operation is still wanted once the play is over.
    #[test]
    fn what_is_made_of_the_world_shown_is_told_apart() {
        let entity = EntityId {
            index: 0,
            generation: 0,
        };
        for asked in [
            EditorRequest::DuplicateEntity { entity },
            EditorRequest::Spawn(crate::ui::editor::SpawnShape::Cube),
            EditorRequest::Menu(MenuAction::Delete),
        ] {
            assert!(asked.is_made_of_the_world(), "{asked:?}");
        }
        for kept in [
            EditorRequest::Menu(MenuAction::Save),
            EditorRequest::Transport(crate::ui::editor::Transport::Play),
            EditorRequest::ReportLoadProblems {
                problems: Vec::new(),
            },
        ] {
            assert!(!kept.is_made_of_the_world(), "{kept:?}");
        }
    }

    /// An asset placed or given to an entity names the project open: a project switch drops it.
    #[test]
    fn placing_or_assigning_an_asset_names_the_project() {
        let asset = crate::asset::AssetUUID::new_v5("models/crate.obj");
        let entity = EntityId {
            index: 0,
            generation: 0,
        };
        assert!(EditorRequest::PlaceAsset {
            asset,
            point: [0.0; 3],
            parent: None,
        }
        .names_the_project());
        assert!(EditorRequest::AssignAsset { asset, entity }.names_the_project());
    }
}
