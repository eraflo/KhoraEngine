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

//! From a source to its program.

use khora_script::modules::SourceLoader;
use khora_script::vm::{DeclaredComponent, DeclaredField, Function};
use khora_script::{
    compile_module, CompileOutcome, MemoryLoader, Program, ENGINE_COMPONENTS_MODULE,
};

use super::listed;

/// Compiles `source` as the one module of its project.
pub fn compile_source(source: &str) -> CompileOutcome {
    compile_modules(&[("main.erg", source)], "main.erg")
}

/// Compiles `entry` among `modules`, each a path and its source.
pub fn compile_modules(modules: &[(&str, &str)], entry: &str) -> CompileOutcome {
    compile_module(&serving(modules), entry)
}

fn serving(modules: &[(&str, &str)]) -> MemoryLoader {
    modules
        .iter()
        .fold(MemoryLoader::new(), |loader, &(path, source)| {
            loader.with(path, source)
        })
}

/// Returns the program of `source`, which compiles without any diagnostic: a
/// warning fails the test as an error does.
pub fn build(source: &str) -> Program {
    program_of(source, compile_source(source))
}

/// Returns the program `outcome` gave for `source`, which compiled without
/// any diagnostic.
pub fn program_of(source: &str, outcome: CompileOutcome) -> Program {
    assert!(
        outcome.diagnostics.is_empty(),
        "should compile with nothing to say:\n{source}\n{:?}",
        listed(source, &outcome.diagnostics)
    );
    outcome.program.expect("a program with no diagnostic")
}

/// Returns the program of `source`, which compiles with a warning and no
/// error.
pub fn build_warned(source: &str) -> Program {
    let outcome = compile_source(source);
    let said = listed(source, &outcome.diagnostics);
    assert!(!said.is_empty(), "should be warned about:\n{source}");
    outcome
        .program
        .unwrap_or_else(|| panic!("should compile:\n{source}\n{said:?}"))
}

/// Serves a project its modules beside an engine module, naming the engine's
/// components the way the engine's own loader does.
pub struct EngineLoader {
    modules: MemoryLoader,
    names: Vec<String>,
}

impl EngineLoader {
    /// Creates a loader serving `modules` and, as the engine's module,
    /// `engine`. That module must compile alone, so that a refusal is always
    /// about `modules`.
    pub fn new(engine: &str, names: &[&str], modules: &[(&str, &str)]) -> Self {
        let loader = Self {
            modules: serving(modules).with(ENGINE_COMPONENTS_MODULE, engine),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        program_of(engine, compile_module(&loader, ENGINE_COMPONENTS_MODULE));
        loader
    }
}

impl SourceLoader for EngineLoader {
    fn load(&self, path: &str) -> Option<String> {
        self.modules.load(path)
    }

    fn engine_components(&self) -> &[String] {
        &self.names
    }
}

/// Returns `main` with the import of the engine's module written above it.
pub fn importing_engine(main: &str) -> String {
    format!("import \"{ENGINE_COMPONENTS_MODULE}\";\n{main}")
}

/// Compiles `main`, which imports the engine's module `engine`, among
/// `others`, each a path and its source.
pub fn compile_with_engine(engine: &str, main: &str, others: &[(&str, &str)]) -> CompileOutcome {
    let main = importing_engine(main);
    let modules = [&[("main.erg", main.as_str())], others].concat();
    compile_module(&EngineLoader::new(engine, &[], &modules), "main.erg")
}

/// Returns the program of `main`, which imports the engine's module `engine`
/// and compiles without any diagnostic.
pub fn build_with_engine(engine: &str, main: &str) -> Program {
    let outcome = compile_with_engine(engine, main, &[]);
    program_of(&importing_engine(main), outcome)
}

/// Returns the function `name` of `program`.
pub fn function<'p>(program: &'p Program, name: &str) -> &'p Function {
    program
        .function(name)
        .unwrap_or_else(|| panic!("`{name}` is a function of the program"))
}

/// Returns the component `name` that `program` declares to the engine.
pub fn declared<'p>(program: &'p Program, name: &str) -> &'p DeclaredComponent {
    program
        .declared
        .iter()
        .find(|declared| declared.name == name)
        .unwrap_or_else(|| {
            let names: Vec<_> = program.declared.iter().map(|d| &d.name).collect();
            panic!("`{name}` is declared; the program declares {names:?}")
        })
}

/// Returns the field `name` of the component `declared`.
pub fn declared_field<'d>(declared: &'d DeclaredComponent, name: &str) -> &'d DeclaredField {
    declared
        .fields
        .iter()
        .find(|field| field.name == name)
        .unwrap_or_else(|| panic!("`{}` declares `{name}`", declared.name))
}

/// Returns `count` integer literals, `0, 1, …`, separated by commas.
pub fn ints(count: usize) -> String {
    let literals: Vec<String> = (0..count).map(|n| n.to_string()).collect();
    literals.join(", ")
}
