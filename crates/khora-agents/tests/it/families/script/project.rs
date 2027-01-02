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

//! A project's modules compiled, and its behaviors attached to the entities of a world.

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;
use khora_data::ecs::{ComponentKey, World};
use khora_io::script::declarations::ScriptDeclarations;
use khora_io::script::mirror::PreludeLoader;
use khora_script::vm::Program;
use khora_script::{compile_module, Diagnostic, MemoryLoader};

/// A project: each module's path and source.
pub(crate) type Project = &'static [(&'static str, &'static str)];

/// `module` compiled among the project's modules, the mirrors available.
pub(crate) fn compile(project: Project, module: &str) -> Program {
    let mut inner = MemoryLoader::new();
    for &(path, source) in project {
        inner = inner.with(path, source);
    }
    let result = compile_module(&PreludeLoader::new(inner), module);
    let errors: Vec<&Diagnostic> = result.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "`{module}` should compile: {errors:?}");
    result.program.expect("a program with no errors")
}

/// What the engine sends for the components `program`, compiled as
/// `module`, declares in that module — the ones it declares through an
/// import are that module's to send.
pub(crate) fn declared_in(module: &str, program: &Program) -> ScriptDeclarations {
    ScriptDeclarations {
        module: module.to_owned(),
        components: program
            .declared
            .iter()
            .filter(|declared| declared.module == module)
            .cloned()
            .collect(),
    }
}

/// The key of the component named `name`.
pub(crate) fn key(world: &World, name: &str) -> ComponentKey {
    world
        .components()
        .key_named(name)
        .unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// Attaches the component `name` to `entity`, its named fields set and the
/// others at their declared defaults — what adding it in the editor, or
/// `Add` from a script, does.
pub(crate) fn attach(
    world: &mut World,
    entity: EntityId,
    name: &str,
    fields: &[(&str, ScriptValue)],
) {
    let key = key(world, name);
    let value = ScriptValue::Struct(
        fields
            .iter()
            .map(|(field, value)| ((*field).to_owned(), value.clone()))
            .collect(),
    );
    world
        .add_runtime_component(entity, key, &value)
        .unwrap_or_else(|e| panic!("`{name}` attaches: {e:?}"));
}

/// Field `field` of `entity`'s `name`, as the `World` holds it.
pub(crate) fn field(
    world: &World,
    entity: EntityId,
    name: &str,
    field: &str,
) -> Option<ScriptValue> {
    let key = key(world, name);
    let slot = world
        .components()
        .vtable(key)
        .and_then(|vtable| vtable.columns.packed())
        .and_then(|packed| packed.slot_of(field))
        .unwrap_or_else(|| panic!("`{name}` has a field `{field}`"));
    world.row(entity, key)?.field(slot)
}

/// Field `field` of `entity`'s `name`, as an `int`.
pub(crate) fn int(world: &World, entity: EntityId, name: &str, name_of_field: &str) -> Option<i64> {
    field(world, entity, name, name_of_field)?.as_int()
}
