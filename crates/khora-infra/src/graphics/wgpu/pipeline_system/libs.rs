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

//! The lib modules the composer holds: built each after its imports, and
//! recomposed one at a time, all or nothing.

use std::collections::HashMap;

use khora_core::renderer::error::RenderError;
use naga_oil::compose::{
    ComposableModuleDescriptor, Composer, ImportDefinition, NagaModuleDescriptor, ShaderDefValue,
    ShaderLanguage, ShaderType,
};

use super::rebuild::inject_float_defs;
use super::{backend_err, compose_err, Inner, LIB_MODULES};

/// Builds a composer holding every lib of `sources`, each added after the libs it imports.
///
/// Each lib is added once, so none is dropped as the dependent of a lib added again.
///
/// # Errors
///
/// Fails when a lib does not compose (no `#define_import_path`, an import
/// no lib of `sources` declares), or when a lib is missing from the composer
/// once all are added: a source declares another lib's import path.
pub(super) fn compose_libs(
    sources: &[(&str, &str)],
    base_defs: &HashMap<String, ShaderDefValue>,
) -> Result<Composer, RenderError> {
    let mut composer = Composer::default();
    let mut pending: Vec<(&str, &str)> = sources.to_vec();
    // A lib whose imports are not added yet fails; it is tried again once
    // others are, until a pass adds none.
    while !pending.is_empty() {
        let before = pending.len();
        let mut first_error = None;
        pending.retain(
            |(path, source)| match add_lib(&mut composer, path, source, base_defs) {
                Ok(()) => false,
                Err(error) => {
                    first_error.get_or_insert(error);
                    true
                }
            },
        );
        match first_error {
            Some(error) if pending.len() == before => return Err(error),
            _ => {}
        }
    }
    if let Some((missing, _)) = sources
        .iter()
        .find(|(path, _)| !composer.contains_module(path))
    {
        return Err(backend_err(&format!(
            "lib `{missing}` is not composed: a source declares its import path in place of its own"
        )));
    }
    Ok(composer)
}

/// Takes into the composer every lib overlay it does not hold yet, and returns
/// the libs taken.
///
/// An overlay that does not compose is set aside, logged: the composer keeps
/// the lib's last source that did, and the overlay is tried again at the next
/// call. One is tried again within a call too, as long as another is taken, so
/// their order does not matter.
pub(super) fn take_lib_overlays(inner: &mut Inner) -> Vec<&'static str> {
    let mut taken = Vec::new();
    loop {
        let before = taken.len();
        let mut set_aside = Vec::new();
        for (path, _) in LIB_MODULES {
            let Some(source) = inner.overlays.sources.get(*path) else {
                continue;
            };
            if inner.composed_libs.get(path) == Some(source) {
                continue;
            }
            let source = source.clone();
            match recompose_lib(inner, path, source) {
                Ok(()) => taken.push(*path),
                Err(error) => set_aside.push((*path, error)),
            }
        }
        if taken.len() == before || set_aside.is_empty() {
            for (path, error) in set_aside {
                log::error!(
                    "shader hot-reload: lib `{path}` does not compose and is set aside, \
                     keeping its previous source: {error}"
                );
            }
            return taken;
        }
    }
}

/// Recomposes the registered lib `path` from `source`, all or nothing.
///
/// On success the composer holds every registered lib, `path` from `source`.
///
/// # Errors
///
/// Fails, leaving the composer and the sources it holds as they were, when
/// the libs do not compose with `source` (see [`compose_libs`]) or when
/// `path` does not compile from it.
fn recompose_lib(inner: &mut Inner, path: &'static str, source: String) -> Result<(), RenderError> {
    let mut sources = held_libs(inner);
    if let Some((_, held)) = sources.iter_mut().find(|(lib, _)| *lib == path) {
        *held = &source;
    }
    let composer = catch_panic(path, || {
        let mut composer = compose_libs(&sources, &inner.base_defs)?;
        compile_lib(&mut composer, path, &source, &inner.base_defs)?;
        Ok::<_, RenderError>(composer)
    })??;
    inner.composer = composer;
    inner.composed_libs.insert(path, source);
    Ok(())
}

/// Returns every registered lib with the source the composer holds it from.
fn held_libs(inner: &Inner) -> Vec<(&str, &str)> {
    LIB_MODULES
        .iter()
        .map(|(path, embedded)| {
            let held = inner.composed_libs.get(path);
            (*path, held.map_or(*embedded, String::as_str))
        })
        .collect()
}

/// Builds the composer afresh from the lib sources it holds.
///
/// # Errors
///
/// Fails, leaving the composer as it was, when they do not compose.
pub(super) fn renew_composer(inner: &mut Inner) -> Result<(), RenderError> {
    inner.composer = compose_libs(&held_libs(inner), &inner.base_defs)?;
    Ok(())
}

/// Runs `compile`, which compiles the shader source of `name`, and turns a
/// panic into an error.
///
/// naga and `naga_oil` panic on a few valid sources, such as an override
/// constant computed from another: a project's shader must not stop the engine.
/// What `compile` was changing is then unfinished, and to be thrown away.
pub(super) fn catch_panic<T>(name: &str, compile: impl FnOnce() -> T) -> Result<T, RenderError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(compile))
        .map_err(|_| backend_err(&format!("the shader compiler panicked on {name}")))
}

/// Compiles the lib `path`, held by `composer`, from its `source`.
///
/// The composer takes a lib without compiling it, so a mistake would show at the
/// first shader using it. Compiled as a shader, its functions are checked whole;
/// imported by that shader too, so are the names other shaders reach. The libs
/// importing `path` are not checked: a rename touches both, one file at a time.
fn compile_lib(
    composer: &mut Composer,
    path: &str,
    source: &str,
    base_defs: &HashMap<String, ShaderDefValue>,
) -> Result<(), RenderError> {
    composer
        .make_naga_module(NagaModuleDescriptor {
            source: &inject_float_defs(source),
            file_path: path,
            shader_defs: base_defs.clone(),
            shader_type: ShaderType::Wgsl,
            additional_imports: &[ImportDefinition {
                import: path.to_owned(),
                items: Vec::new(),
            }],
        })
        .map_err(|e| compose_err(path, e))?;
    Ok(())
}

/// Returns the engine's own source of every registered lib, by import path.
pub(super) fn engine_lib_sources() -> HashMap<&'static str, String> {
    LIB_MODULES
        .iter()
        .map(|(path, source)| (*path, (*source).to_owned()))
        .collect()
}

/// Adds the lib `path` to `composer` from `source`, with the float constants and `base_defs`.
fn add_lib(
    composer: &mut Composer,
    path: &str,
    source: &str,
    base_defs: &HashMap<String, ShaderDefValue>,
) -> Result<(), RenderError> {
    let patched = inject_float_defs(source);
    composer
        .add_composable_module(ComposableModuleDescriptor {
            source: &patched,
            file_path: path,
            language: ShaderLanguage::Wgsl,
            shader_defs: base_defs.clone(),
            ..Default::default()
        })
        .map_err(|e| compose_err(path, e))?;
    Ok(())
}
