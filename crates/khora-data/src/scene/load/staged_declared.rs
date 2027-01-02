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

//! A row of a component declared while the engine runs, read and not yet written.

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;

use crate::ecs::packed::PackedColumn;
use crate::ecs::{AnyVec, ComponentKey, World};
use crate::scene::component_registration::PendingComponent;

/// A declared component's row, read: its values by field name, the rest its defaults.
///
/// Placed by the fields of the column it lands in, the world's when the load commits.
pub(in crate::scene) struct StagedDeclared {
    pub(in crate::scene) key: ComponentKey,
    pub(in crate::scene) values: Vec<(String, ScriptValue)>,
}

impl PendingComponent for StagedDeclared {
    fn push_into(self: Box<Self>, column: &mut dyn AnyVec) {
        let Some(column) = column.as_any_mut().downcast_mut::<PackedColumn>() else {
            log::error!("a declared component's row met a column that is not packed");
            return;
        };
        column.push_defaults();
        let row = column.len() - 1;
        for (field, value) in self.values {
            let Some(slot) = column.layout().slot_of(&field) else {
                continue;
            };
            // A field the world gave another kind since the load was read
            // keeps its default.
            if let Some((value, _)) = column.layout().fit(slot, &value) {
                let _ = column.set(row, slot, &value);
            }
        }
    }

    fn commit(self: Box<Self>, world: &mut World, entity: EntityId) -> Result<(), String> {
        let key = self.key;
        world
            .attach(entity, key, |column| self.push_into(column))
            .map(|_| ())
            .map_err(|error| format!("{error:?}"))
    }

    fn replace(self: Box<Self>, world: &mut World, entity: EntityId) -> Result<(), String> {
        let Some(mut row) = world.row_mut(entity, self.key) else {
            return self.commit(world, entity);
        };
        let layout = row
            .vtable()
            .columns
            .packed()
            .cloned()
            .ok_or_else(|| "a declared component is not stored packed".to_owned())?;
        // A field not given takes its default, as on an entity being made.
        let fields: Vec<ScriptValue> = layout
            .fields()
            .iter()
            .enumerate()
            .map(|(slot, field)| {
                let given = self.values.iter().find(|(name, _)| *name == field.name);
                given
                    .and_then(|(_, value)| layout.fit(slot, value))
                    .map_or_else(|| field.default.clone(), |(value, _)| value)
            })
            .collect();
        let patch: Vec<(usize, &ScriptValue)> = fields.iter().enumerate().collect();
        row.write_fields(&patch)
            .map_err(|error| format!("{error:?}"))
    }
}
