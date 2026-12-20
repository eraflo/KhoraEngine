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

//! What a script asks the engine to do to the `World`, applied at the frame
//! boundary. See the book: concepts/scripting/writing.md, "A script never writes the world".
//!
//! Transform writes, the bulk of gameplay, are typed variants with no lookup;
//! other components go by [`ComponentName`]. Sounds and impulses are not world
//! writes: they go to their subsystems' decks.

use std::sync::Arc;

use crate::asset::AssetUUID;
use crate::ecs::entity::EntityId;
use crate::math::{Quaternion, Vec3};

use super::{ColumnBatch, ScriptValue};

/// The name of a component type, as a script spells it.
///
/// A newtype, so its representation can change without touching a call site.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComponentName(String);

impl ComponentName {
    /// Names a component type.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Returns the name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ComponentName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for ComponentName {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

/// An effect a script asks the engine to apply.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldCommand {
    /// Places the entity, replacing its translation.
    SetTranslation {
        /// The entity to move.
        entity: EntityId,
        /// The new translation.
        value: Vec3,
    },
    /// Moves the entity by `delta`, relative to where it already is.
    ///
    /// Two scripts nudging the same entity **compose**, so this is no
    /// conflict; two placing it with [`Self::SetTranslation`] are one.
    Translate {
        /// The entity to move.
        entity: EntityId,
        /// How far, in world space.
        delta: Vec3,
    },
    /// Replaces the entity's rotation.
    SetRotation {
        /// The entity to turn.
        entity: EntityId,
        /// The new rotation.
        value: Quaternion,
    },
    /// Replaces the entity's scale.
    SetScale {
        /// The entity to resize.
        entity: EntityId,
        /// The new scale.
        value: Vec3,
    },
    /// Re-parents the entity, or detaches it when `parent` is `None`.
    SetParent {
        /// The child.
        entity: EntityId,
        /// The new parent, or `None` to detach.
        parent: Option<EntityId>,
    },
    /// Creates an entity carrying the given components.
    ///
    /// The components are named one by one, as the script wrote them; an
    /// entity made from a prefab is a [`WorldCommand::SpawnPrefab`].
    ///
    /// The entity's id is reserved in the turn that queued this, from the
    /// world's [`EntityReserver`](crate::ecs::EntityReserver), so the commands
    /// that follow can configure it. The boundary commits the id when every
    /// component is accepted, and releases it otherwise.
    Spawn {
        /// The id reserved for it.
        entity: EntityId,
        /// Where to place it: a spawn always places, and the spawner knows
        /// where.
        position: Vec3,
        /// How to orient it.
        rotation: Quaternion,
        /// Everything else it should carry.
        components: Vec<(ComponentName, ScriptValue)>,
    },
    /// Brings a prefab into the world as a linked instance whose root sits at
    /// an id reserved in the turn.
    SpawnPrefab {
        /// The id reserved for the instance's root.
        entity: EntityId,
        /// The prefab, by its asset identity.
        prefab: AssetUUID,
        /// Where to place the root.
        position: Vec3,
        /// How to orient the root, or `None` to keep the prefab's rotation.
        rotation: Option<Quaternion>,
        /// Components merged onto the root's, or added when it has none.
        components: Vec<(ComponentName, ScriptValue)>,
    },
    /// Gives the entity the material `material`.
    SetMaterial {
        /// The entity.
        entity: EntityId,
        /// The material, with its kind and the form naming it.
        material: super::ScriptAsset,
    },
    /// Destroys the entity.
    Despawn {
        /// The entity to destroy.
        entity: EntityId,
    },
    /// Overwrites a component the entity already has.
    SetComponent {
        /// The entity.
        entity: EntityId,
        /// The component type.
        component: ComponentName,
        /// The new value.
        value: ScriptValue,
    },
    /// Attaches a component.
    AddComponent {
        /// The entity.
        entity: EntityId,
        /// The component type.
        component: ComponentName,
        /// Its initial value.
        value: ScriptValue,
    },
    /// Detaches a component.
    RemoveComponent {
        /// The entity.
        entity: EntityId,
        /// The component type.
        component: ComponentName,
    },
    /// Writes many rows of one component, in one pass at the boundary.
    WriteColumn {
        /// The component type.
        component: ComponentName,
        /// The rows, and the fields each writes.
        batch: Arc<ColumnBatch>,
    },
}

impl WorldCommand {
    /// Returns the entity the command acts on, if it acts on an existing one.
    ///
    /// `None` for a spawn, whose subject does not exist yet, and for
    /// [`Self::WriteColumn`], which acts on many.
    pub fn entity(&self) -> Option<EntityId> {
        match self {
            Self::SetTranslation { entity, .. }
            | Self::Translate { entity, .. }
            | Self::SetRotation { entity, .. }
            | Self::SetScale { entity, .. }
            | Self::SetParent { entity, .. }
            | Self::Despawn { entity }
            | Self::SetComponent { entity, .. }
            | Self::AddComponent { entity, .. }
            | Self::RemoveComponent { entity, .. }
            | Self::SetMaterial { entity, .. } => Some(*entity),
            Self::Spawn { .. } | Self::SpawnPrefab { .. } => None,
            Self::WriteColumn { .. } => None,
        }
    }

    /// Calls `f` with every entity and target this command overwrites.
    ///
    /// None for a command that cannot lose a write, one per field for a field
    /// write, one per row and field for a [`Self::WriteColumn`]. The targets
    /// borrow from the command, so a caller may keep them while it counts.
    pub fn for_each_write_target<'a>(&'a self, mut f: impl FnMut(EntityId, WriteTargetRef<'a>)) {
        match self {
            Self::SetTranslation { entity, .. } => f(*entity, WriteTargetRef::Translation),
            Self::SetRotation { entity, .. } => f(*entity, WriteTargetRef::Rotation),
            Self::SetScale { entity, .. } => f(*entity, WriteTargetRef::Scale),
            Self::SetParent { entity, .. } => f(*entity, WriteTargetRef::Parent),
            Self::Despawn { entity } => f(*entity, WriteTargetRef::Existence),
            Self::SetMaterial { entity, .. } => f(*entity, WriteTargetRef::Material),
            // A patch overwrites the fields it names, and only those.
            Self::SetComponent {
                entity,
                component,
                value: ScriptValue::Struct(fields),
            } => {
                for (field, _) in fields {
                    f(*entity, WriteTargetRef::Field(component, field));
                }
            }
            // Nothing to write: nothing lost.
            Self::SetComponent {
                value: ScriptValue::Unit,
                ..
            } => {}
            // A value that is not a patch, an add, a removal: the whole
            // component.
            Self::SetComponent {
                entity, component, ..
            }
            | Self::AddComponent {
                entity, component, ..
            }
            | Self::RemoveComponent { entity, component } => {
                f(*entity, WriteTargetRef::Component(component));
            }
            Self::WriteColumn { component, batch } => {
                for (entity, _) in batch.rows() {
                    for field in batch.fields() {
                        f(entity, WriteTargetRef::Field(component, field));
                    }
                }
            }
            // A spawn writes over nothing: its entity did not exist.
            Self::Translate { .. } | Self::Spawn { .. } | Self::SpawnPrefab { .. } => {}
        }
    }
}

/// What an absolute write lands on.
///
/// Only what one command can *silently overwrite* for another. Accumulating
/// commands have no target because they cannot lose a write.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WriteTarget {
    /// The entity's translation.
    Translation,
    /// The entity's rotation.
    Rotation,
    /// The entity's scale.
    Scale,
    /// The entity's parent.
    Parent,
    /// Whether the entity exists at all.
    Existence,
    /// The entity's material.
    Material,
    /// One component's value.
    Component(ComponentName),
    /// One field of one component.
    Field(ComponentName, String),
}

impl std::fmt::Display for WriteTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Translation => f.write_str("translation"),
            Self::Rotation => f.write_str("rotation"),
            Self::Scale => f.write_str("scale"),
            Self::Parent => f.write_str("parent"),
            Self::Existence => f.write_str("existence"),
            Self::Material => f.write_str("material"),
            Self::Component(name) => write!(f, "component {name}"),
            Self::Field(name, field) => write!(f, "component {name} field {field}"),
        }
    }
}

/// A [`WriteTarget`] borrowed from the command that writes it, so counting
/// the targets of a large batch allocates nothing per cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WriteTargetRef<'a> {
    /// The entity's translation.
    Translation,
    /// The entity's rotation.
    Rotation,
    /// The entity's scale.
    Scale,
    /// The entity's parent.
    Parent,
    /// Whether the entity exists at all.
    Existence,
    /// The entity's material.
    Material,
    /// One component's value, whole.
    Component(&'a ComponentName),
    /// One field of one component.
    Field(&'a ComponentName, &'a str),
}

impl WriteTargetRef<'_> {
    /// Returns the owned target.
    pub fn into_owned(self) -> WriteTarget {
        match self {
            Self::Translation => WriteTarget::Translation,
            Self::Rotation => WriteTarget::Rotation,
            Self::Scale => WriteTarget::Scale,
            Self::Parent => WriteTarget::Parent,
            Self::Existence => WriteTarget::Existence,
            Self::Material => WriteTarget::Material,
            Self::Component(name) => WriteTarget::Component(name.clone()),
            Self::Field(name, field) => WriteTarget::Field(name.clone(), field.to_owned()),
        }
    }
}
