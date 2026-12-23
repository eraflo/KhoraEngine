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

//! Which pipelines depend on which shader modules, from their `#import`s.

use std::collections::HashSet;

use khora_core::renderer::api::pipeline::{ComputePipelineKey, PipelineKey};
use naga_oil::compose::get_preprocessor_data;

use super::{Inner, PIPELINE_MODULES};

/// Returns the source the composer holds a lib from, or `None` for an unknown one.
///
/// An overlay set aside because it does not compose is not it.
pub(super) fn resolve_lib_source(inner: &Inner, path: &str) -> Option<String> {
    inner.composed_libs.get(path).cloned()
}

/// Returns the current source for a pipeline module name: overlay first, then
/// the engine's own.
pub(super) fn resolve_pipeline_source(inner: &Inner, name: &str) -> Option<String> {
    if let Some(src) = inner.overlays.sources.get(name) {
        return Some(src.clone());
    }
    PIPELINE_MODULES
        .iter()
        .find(|(module, _)| *module == name)
        .map(|(_, source)| (*source).to_owned())
}

/// Returns the cached render-pipeline keys whose module graph transitively
/// includes any of the `dirty` logical names (the pipeline's own module or any imported lib).
pub(super) fn affected_render_pipelines(inner: &Inner, dirty: &[String]) -> Vec<PipelineKey> {
    let keys = inner.render_pipelines.keys();
    let affected = affected_names(inner, keys.clone().map(|key| key.shader), dirty);
    keys.filter(|key| affected.contains(key.shader))
        .cloned()
        .collect()
}

/// Returns the cached compute-pipeline keys affected by any `dirty` logical name.
pub(super) fn affected_compute_pipelines(
    inner: &Inner,
    dirty: &[String],
) -> Vec<ComputePipelineKey> {
    let keys = inner.compute_pipelines.keys();
    let affected = affected_names(inner, keys.clone().map(|key| key.shader), dirty);
    keys.filter(|key| affected.contains(key.shader))
        .cloned()
        .collect()
}

/// Returns the name of every cached shader module composed from a `dirty` source,
/// its own or an imported lib's, whether or not a pipeline was built from it.
pub(super) fn affected_modules(inner: &Inner, dirty: &[String]) -> HashSet<String> {
    let names = inner.modules.keys().map(|(name, _)| name.as_str());
    let affected = affected_names(inner, names, dirty);
    affected.into_iter().map(str::to_owned).collect()
}

/// Returns those of the pipeline modules `names` that depend on any of `dirty`.
///
/// A name is looked at once, however many variants are cached under it.
fn affected_names<'a>(
    inner: &Inner,
    names: impl Iterator<Item = &'a str>,
    dirty: &[String],
) -> HashSet<&'a str> {
    let dirty: HashSet<&str> = dirty.iter().map(String::as_str).collect();
    let mut names: HashSet<&str> = names.collect();
    names.retain(|name| pipeline_depends_on(inner, name, &dirty));
    names
}

/// Returns true if pipeline `name`'s module graph (its own source plus the transitive
/// closure of its `#import`ed lib modules) includes any of `dirty`.
pub(super) fn pipeline_depends_on(inner: &Inner, name: &str, dirty: &HashSet<&str>) -> bool {
    if dirty.contains(name) {
        return true;
    }
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = match resolve_pipeline_source(inner, name) {
        Some(src) => imported_modules(&src),
        None => return false,
    };
    while let Some(import) = stack.pop() {
        if dirty.contains(import.as_str()) {
            return true;
        }
        if !visited.insert(import.clone()) {
            continue;
        }
        if let Some(src) = resolve_lib_source(inner, &import) {
            stack.extend(imported_modules(&src));
        }
    }
    false
}

/// Returns the path of every module a WGSL source uses, as `naga_oil` reads it.
///
/// Every form counts: an item, a group, an alias, a full path in the code
/// without `#import`, and one under a shader def that is off. A source whose
/// imports cannot be read uses none.
fn imported_modules(source: &str) -> Vec<String> {
    let (_, imports, _) = get_preprocessor_data(source);
    imports.into_iter().map(|used| used.import).collect()
}
