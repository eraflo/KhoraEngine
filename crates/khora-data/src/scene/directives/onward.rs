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

//! An entity that changed level more than once: what the moves of a file say of it together.

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use super::project::Project;
use super::Directive;

/// Returns the levels `directives` move an entity to, then on from, that `is_known` does not know:
/// their files are gone. Each has an id of its own.
pub(super) fn gone_since(
    directives: &[&Directive],
    is_known: impl Fn(&str) -> bool,
) -> HashMap<String, AssetUUID> {
    let mut gone = HashMap::new();
    for (index, directive) in directives.iter().enumerate() {
        let Directive::Moved { entity, to, .. } = directive else {
            continue;
        };
        let mut later = directives[index + 1..].iter();
        let is_left = later.any(|later| {
            matches!(later, Directive::Moved { entity: moved, from, .. } if moved == entity && from == to)
        });
        if is_left && !is_known(to) {
            gone.insert(to.clone(), AssetUUID::new_v5(&format!("gone: {to}")));
        }
    }
    gone
}

/// Returns the first of `later` that moves `entity` out of the level called `from`, by its place
/// among them, and the level it goes to.
pub(super) fn next_move<'d>(
    project: &Project<'_>,
    entity: PersistentId,
    from: &str,
    later: &[&'d Directive],
) -> Option<(usize, &'d str)> {
    let here = project.level_named(from).ok();
    later.iter().enumerate().find_map(|(index, directive)| {
        let Directive::Moved {
            entity: moved,
            from,
            to,
            ..
        } = directive
        else {
            return None;
        };
        let is_from = here.is_some() && here == project.level_named(from).ok();
        (*moved == entity && is_from).then_some((index, to.as_str()))
    })
}

/// Returns the level that has `entity`, moved to the one called `to`: that one, or where `later`
/// directives moved it since.
pub(super) fn where_it_went<'d>(
    project: &mut Project<'_>,
    entity: PersistentId,
    mut to: &'d str,
    mut later: &[&'d Directive],
) -> &'d str {
    while let Some((index, next)) = next_move(project, entity, to, later) {
        if holds(project, to, entity) {
            break;
        }
        to = next;
        later = &later[index + 1..];
    }
    to
}

/// Returns whether the level called `name` has `entity` today.
pub(super) fn holds(project: &mut Project<'_>, name: &str, entity: PersistentId) -> bool {
    let Ok(id) = project.level_named(name) else {
        return false;
    };
    let read = project.level(Some(ZoneId::of_level(id)), id);
    read.is_ok_and(|read| read.level.key(entity).is_some())
}
