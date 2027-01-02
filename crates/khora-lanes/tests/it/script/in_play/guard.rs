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

//! One guard: its components declared in a world, and its fields as the scripting world holds them.

use khora_core::ecs::entity::EntityId;
use khora_data::ecs::World;
use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_script::arena::Persisted;

use super::behavior_session::{compile, declared_in, Project, Session};

/// The module a guard's project declares its `Guard` in.
pub const MODULE: &str = "ai/guard.erg";

/// Registers the components of `project`'s guard — `Guard` and its state
/// companion `Guard#state` — in `world`, as the engine does once its scripts
/// compile.
pub fn declare(world: &mut World, project: Project) {
    let report = apply_declarations(
        world,
        &mut DeclaredComponents::default(),
        &[declared_in(MODULE, &compile(project, MODULE))],
    );
    assert!(report.refused.is_empty(), "{report:?}");
}

/// Returns `field` of `guard`, as the scripting world holds it.
pub fn held_int(session: &Session, guard: EntityId, field: &str) -> Option<i64> {
    let layout = (session.scripts.program(MODULE).expect("loaded")).layout("Guard");
    let slot = layout.expect("declared").slot_of(field);
    let held = session.scripts.peek(guard, "Guard")?;
    match held.fields.get(slot.expect("the field is declared"))? {
        Persisted::Scalar(value) => value.as_int(),
        _ => None,
    }
}
