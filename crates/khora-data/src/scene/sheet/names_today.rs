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

//! Where a path an older build wrote leads in a component as this build names it.

use khora_core::ecs::entity::EntityId;

use super::leaf_path::{LeafPath, LeafStep};
use super::leaves::{fields_mut, variant_mut};
use crate::ecs::{Name, World};
use crate::scene::component_registration::{component_to_record, ComponentRegistration};
use crate::scene::declared_cells::AsTheyAre;
use crate::scene::record::{EntityRef, Record, ReferenceWriter, ReportKind};

/// Where a path leads today.
pub(super) enum Today {
    /// To a value of the component.
    At {
        /// Its path today.
        path: LeafPath,
        /// Each name read from a former one: where it is, and the former one.
        renamed: Vec<(LeafPath, String)>,
    },
    /// To a field or a variant the component's type does not have.
    Gone(LeafPath),
}

/// Returns where `path` leads in `below`, a component of the level read by this build.
///
/// `None` when `below` cannot tell: it holds another variant than the path goes into.
pub(super) fn today_of(
    registration: Option<&ComponentRegistration>,
    path: &LeafPath,
    below: &Record,
) -> Option<Today> {
    let mut below = below.clone();
    let mut today = LeafPath::default();
    let mut renamed = Vec::new();
    for (index, step) in path.0.iter().enumerate() {
        if leads(&mut below, &today, step) {
            today.0.push(step.clone());
            continue;
        }
        let known = registration.and_then(|known| renamed_step(known, &mut below, &today, step));
        match (known, step) {
            (Some(name), LeafStep::Field(from) | LeafStep::Variant(from)) => {
                today.0.push(name);
                renamed.push((today.clone(), from.clone()));
            }
            (None, LeafStep::Variant(variant))
                if !registration.is_some_and(|known| lacks(known, &mut below, &today, variant)) =>
            {
                return None;
            }
            (None, _) => {
                today.0.extend(path.0[index..].iter().cloned());
                return Some(Today::Gone(today));
            }
        }
    }
    Some(Today::At {
        path: today,
        renamed,
    })
}

/// Returns where `path` leads in the component `registration` describes, with no level to
/// tell: read in the component's default.
///
/// As it is written when the default is of another variant, or there is none.
pub(in crate::scene) fn path_today(
    registration: &ComponentRegistration,
    path: &LeafPath,
) -> LeafPath {
    let is_current = |name: &str| {
        let mut fields = registration.shape.fields().iter();
        fields.any(|field| field.name == name)
    };
    match path.0.as_slice() {
        [] => return path.clone(),
        [LeafStep::Field(name)] if is_current(name) => return path.clone(),
        _ => {}
    }
    let today = default_of(registration);
    match today.and_then(|default| today_of(Some(registration), path, &default)) {
        Some(Today::At { path, .. }) => path,
        _ => path.clone(),
    }
}

/// Returns the default of the component `registration` describes; `None` when it has none.
pub(in crate::scene) fn default_of(registration: &ComponentRegistration) -> Option<Record> {
    struct Nobody;
    impl ReferenceWriter for Nobody {
        fn write_entity(&mut self, _: EntityId) -> EntityRef {
            EntityRef::Outside
        }
    }
    let mut world = World::new();
    let entity = world.spawn(Name::default());
    (registration.create_default)(&mut world, entity).ok()?;
    component_to_record(registration, &world, entity, &mut Nobody)?.ok()
}

/// Returns whether `step` goes on from `path` in `component`.
fn leads(component: &mut Record, path: &LeafPath, step: &LeafStep) -> bool {
    match step {
        LeafStep::Field(name) => fields_mut(component, path)
            .is_some_and(|fields| fields.iter().any(|(field, _)| field == name)),
        LeafStep::Variant(name) => {
            variant_mut(component, path).is_some_and(|variant| variant == name)
        }
    }
}

/// Returns today's name of the former name `step` gives at `path` of `component`.
///
/// Each of today's names is tried under the former one: the type itself says which it
/// reads it as. `component` is left as it was.
fn renamed_step(
    registration: &ComponentRegistration,
    component: &mut Record,
    path: &LeafPath,
    step: &LeafStep,
) -> Option<LeafStep> {
    match step {
        LeafStep::Field(former) => (0..fields_mut(component, path)?.len()).find_map(|index| {
            let field = &mut fields_mut(component, path)?[index].0;
            let name = std::mem::replace(field, former.clone().into());
            let found = LeafStep::Field(name.to_string());
            let read = is_read_as(registration, component, path, &found, former);
            fields_mut(component, path)?[index].0 = name;
            read.then_some(found)
        }),
        LeafStep::Variant(former) => {
            let variant = variant_mut(component, path)?;
            let name = std::mem::replace(variant, former.clone().into());
            let found = LeafStep::Variant(name.to_string());
            let read = is_read_as(registration, component, path, &found, former);
            *variant_mut(component, path)? = name;
            read.then_some(found)
        }
    }
}

/// Returns whether the enum at `path` of `component` has no variant named `variant`.
///
/// `component` is left as it was.
fn lacks(
    registration: &ComponentRegistration,
    component: &mut Record,
    path: &LeafPath,
    variant: &str,
) -> bool {
    let Some(held) = variant_mut(component, path) else {
        return false;
    };
    let name = std::mem::replace(held, variant.into());
    let read = (registration.stage)(component, &mut AsTheyAre);
    if let Some(held) = variant_mut(component, path) {
        *held = name;
    }
    read.is_err_and(|error| error.is_no_variant(variant))
}

/// Returns whether reading `component` says `name`, at `path`, was read from `former`.
fn is_read_as(
    registration: &ComponentRegistration,
    component: &Record,
    path: &LeafPath,
    name: &LeafStep,
    former: &str,
) -> bool {
    let Ok(staged) = (registration.stage)(component, &mut AsTheyAre) else {
        return false;
    };
    let mut path = path.clone();
    path.0.push(name.clone());
    let path = path.to_string();
    staged.report.iter().any(|entry| {
        entry.path == path && matches!(&entry.kind, ReportKind::Renamed { from } if from == former)
    })
}
