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

//! What the editor's inspector shows of the entity it inspects, and the
//! edits it sends back to the world.

use crate::asset::AssetUUID;
use crate::ecs::entity::EntityId;

pub use super::property_edit::PropertyEdit;
pub use super::stamp_apply_scope::StampApplyScope;

/// Snapshot of one component on an inspected entity, as JSON.
///
/// Captured by the macro-generated `ComponentRegistration::to_json`, so any
/// type deriving `Component` shows up here with no editor code.
#[derive(Debug, Clone)]
pub struct ComponentJson {
    /// `ComponentRegistration::type_name` — card title and lookup key.
    pub type_name: String,
    /// The component's `SemanticDomain`, as its index.
    ///
    /// `None` when the type is not registered on a CRPECS page.
    pub domain: Option<u8>,
    /// Live JSON value, shaped as the component's `Serializable<Type>` form.
    pub value: serde_json::Value,
}

/// Snapshot of an inspected entity.
///
/// The entity's `Name` shows in the inspector header, not as a component card.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct InspectedEntity {
    pub entity: EntityId,
    pub name: String,
    /// Every component on this entity, captured as JSON.
    pub components_json: Vec<ComponentJson>,
    /// The imprint the entity belongs to, and how it differs from
    /// its stamp — `None` for an entity that is no part of an imprint.
    pub stamp: Option<InspectedImprint>,
    /// Every component a script declared on this entity, as a typed card —
    /// read from its layout, not through JSON.
    pub declared: Vec<super::declared::DeclaredCard>,
}

/// What an inspected entity overrides of the stamp of its imprint.
#[derive(Debug, Clone)]
pub struct InspectedImprint {
    /// The root of the innermost imprint holding the entity.
    pub root: EntityId,
    /// The stamp that imprint links to.
    pub stamp: AssetUUID,
    /// The stamp's file, relative to the project's `assets/`, where known.
    pub stamp_path: Option<String>,
    /// Whether the inspected entity is the imprint root itself.
    pub is_root: bool,
    /// Each component that differs from the stamp's: added by the
    /// imprint, or with the paths of its overridden fields.
    pub components: Vec<ComponentOverride>,
    /// The components the stamp gives the entity and the imprint removed,
    /// by type name.
    pub removed: Vec<String>,
    /// The stamp's value of each component the stamp gives the entity, by
    /// type name — what a revert writes back.
    pub stamp_json: Vec<(String, serde_json::Value)>,
    /// The stamp's fields of each declared component the stamp gives the
    /// entity, by component name — what a revert writes back.
    pub stamp_declared: Vec<(String, Vec<(String, crate::script::ScriptValue)>)>,
    /// Whether the stamp takes no changes, being part of an imported file (a glTF scene).
    ///
    /// The editor never writes it; its imprint's changes stay on the imprint.
    pub read_only: bool,
}

impl InspectedImprint {
    /// Returns how many overrides the entity carries.
    ///
    /// Counts overridden fields, added components and removed components.
    pub fn override_count(&self) -> usize {
        let components: usize = self
            .components
            .iter()
            .map(|component| {
                if component.added {
                    1
                } else {
                    component.fields.len()
                }
            })
            .sum();
        components + self.removed.len()
    }

    /// Returns the overridden field paths of the component `type_name`, empty when none.
    pub fn fields_of(&self, type_name: &str) -> &[Vec<String>] {
        self.components
            .iter()
            .find(|component| component.type_name == type_name)
            .map_or(&[], |component| component.fields.as_slice())
    }
}

/// One component of an imprint member that differs from the stamp's.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentOverride {
    /// The component's registered type name.
    pub type_name: String,
    /// Whether the imprint added the component: the stamp does not give
    /// it to this member.
    pub added: bool,
    /// The paths of the fields whose values differ from the stamp's, from
    /// the component's root.
    pub fields: Vec<Vec<String>>,
}
