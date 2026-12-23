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

use super::{Inner, LIB_MODULES, PIPELINE_MODULES};

/// Returns the current source for a lib import path, or `None` for an unknown one.
///
/// The overlay comes first, then the source the composer holds the lib from.
pub(super) fn resolve_lib_source(inner: &Inner, path: &str) -> Option<String> {
    inner
        .overlays
        .sources
        .get(path)
        .or_else(|| inner.composed_libs.get(path))
        .cloned()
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
    let dirty_set: HashSet<&str> = dirty.iter().map(String::as_str).collect();
    inner
        .render_pipelines
        .keys()
        .filter(|key| pipeline_depends_on(inner, key.shader, &dirty_set))
        .cloned()
        .collect()
}

/// Returns the cached compute-pipeline keys affected by any `dirty` logical name.
pub(super) fn affected_compute_pipelines(
    inner: &Inner,
    dirty: &[String],
) -> Vec<ComputePipelineKey> {
    let dirty_set: HashSet<&str> = dirty.iter().map(String::as_str).collect();
    inner
        .compute_pipelines
        .keys()
        .filter(|key| pipeline_depends_on(inner, key.shader, &dirty_set))
        .cloned()
        .collect()
}

/// Returns the name of every cached shader module composed from a `dirty` source,
/// its own or an imported lib's, whether or not a pipeline was built from it.
pub(super) fn affected_modules(inner: &Inner, dirty: &[String]) -> HashSet<String> {
    let dirty_set: HashSet<&str> = dirty.iter().map(String::as_str).collect();
    inner
        .modules
        .keys()
        .filter(|(name, _)| pipeline_depends_on(inner, name, &dirty_set))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Returns true if pipeline `name`'s module graph (its own source plus the transitive
/// closure of its `#import`ed lib modules) includes any of `dirty`.
pub(super) fn pipeline_depends_on(inner: &Inner, name: &str, dirty: &HashSet<&str>) -> bool {
    if dirty.contains(name) {
        return true;
    }
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = match resolve_pipeline_source(inner, name) {
        Some(src) => parse_imports(&src),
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
            stack.extend(parse_imports(&src));
        }
    }
    false
}

/// Returns the module path of every `#import` in a WGSL source.
///
/// An item import (`khora::std::material_textures::sample_albedo`) collapses to
/// its module: the longest registered lib path it starts with.
pub(super) fn parse_imports(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("#import") else {
            continue;
        };
        let rest = rest.trim();
        // Path token ends at whitespace or the start of a `{...}` item list.
        let token: String = rest
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '{')
            .collect();
        let token = token.trim_end_matches("::");
        if token.is_empty() {
            continue;
        }
        out.push(longest_lib_prefix(token).unwrap_or_else(|| token.to_string()));
    }
    out
}

/// Returns the longest registered lib import path that is a segment-wise
/// prefix of `token`, or `None` if none match.
fn longest_lib_prefix(token: &str) -> Option<String> {
    let mut best: Option<&str> = None;
    for (path, _) in LIB_MODULES {
        let is_prefix = token == *path || token.starts_with(&format!("{path}::"));
        if is_prefix && best.is_none_or(|b| path.len() > b.len()) {
            best = Some(path);
        }
    }
    best.map(str::to_string)
}
