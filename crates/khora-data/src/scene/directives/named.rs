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

//! What a directive names of a component, by its names of today.

use super::values::{held_at, steps, Held};
use crate::scene::component_registration::{registration_named, ComponentRegistration};
use crate::scene::record::Record;
use crate::scene::sheet::{bare, default_of, path_today, LeafPath, LeafStep};
use crate::scene::LoadCatalog;

/// Returns the name this build gives the component called `name`, maybe by a former one.
pub(super) fn name_today(name: &str) -> &str {
    registration_named(name).map_or(name, |known| known.type_name)
}

/// Returns `path` in the component called `name` as this build names it.
///
/// # Errors
///
/// No component has that name, or it has no such field: what a variant or an option may hold is
/// not told.
pub(super) fn path_named(
    catalog: &LoadCatalog,
    name: &str,
    path: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(known) = registration_named(name) {
        return path.map(|path| path_in(known, path)).transpose();
    }
    let declared = catalog.declaration_of(name);
    let declared = declared.ok_or_else(|| format!("no component is called `{name}`"))?;
    let Some(path) = path else {
        return Ok(None);
    };
    let first = steps(path).first().copied().unwrap_or_default();
    match declared.fields.iter().any(|field| field.name == first) {
        true => Ok(Some(path.to_owned())),
        false => Err(no_field(name, first)),
    }
}

/// Returns `path` as the type of `known` names it, read in its default.
fn path_in(known: &ComponentRegistration, path: &str) -> Result<String, String> {
    let Some(mut default) = default_of(known) else {
        return Ok(path.to_owned());
    };
    let mut today = LeafPath::default();
    let mut rest = steps(path).into_iter();
    for name in rest.by_ref() {
        let so_far = today.to_string();
        let (step, is_there, is_told) = match held_at(&mut default, &steps(&so_far)) {
            Some(Held::Fields(fields)) => {
                let is_there = fields.iter().any(|(field, _)| field == name);
                (LeafStep::Field(name.to_owned()), is_there, true)
            }
            Some(Held::Value(value)) => match bare(value) {
                Record::Struct { fields, .. } => {
                    let is_there = fields.iter().any(|(field, _)| field == name);
                    (LeafStep::Field(name.to_owned()), is_there, true)
                }
                Record::Variant { variant, .. } => {
                    (LeafStep::Variant(name.to_owned()), variant == name, false)
                }
                Record::Some(_) | Record::None | Record::Map(_) | Record::Seq(_) => {
                    return Ok(path.to_owned());
                }
                _ => return Err(no_field(known.type_name, path)),
            },
            None => return Ok(path.to_owned()),
        };
        today.0.push(step);
        if is_there {
            continue;
        }
        let former = today.clone();
        today = path_today(known, &today);
        if today != former {
            continue;
        }
        if is_told {
            return Err(no_field(known.type_name, path));
        }
        break;
    }
    let today = today.to_string();
    Ok(rest.fold(today, |path, step| format!("{path}.{step}")))
}

fn no_field(component: &str, path: &str) -> String {
    format!("`{component}` has no field `{path}`")
}
