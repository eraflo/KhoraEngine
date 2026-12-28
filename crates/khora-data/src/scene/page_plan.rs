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

//! One page of a load, its names resolved, and the check that a load's pages fit together.
//!
//! See the book: concepts/serialization.md, "Atomic loading".

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::load_catalog::LoadCatalog;
use super::loaded::Loaded;
use crate::ecs::{ComponentKey, SemanticDomain};

/// One page of a load, its names resolved.
///
/// Its rows' identities and, per kept column, its position in the file and how it is read.
pub(super) struct PagePlan<'r> {
    pub(super) rows: &'r [PersistentId],
    pub(super) columns: Vec<(usize, Loaded)>,
}

/// Checks that a load's pages fit together, or returns why they don't.
///
/// Every entity is listed once, a page holds only listed entities, once each,
/// and an entity holds a component once, whichever of its pages names it.
///
/// Returns the entities several of whose pages hold components of one domain
/// of `world`: a component changed domain since the file was written, and
/// their rows are to be joined into one.
pub(super) fn check_plans(
    world: &LoadCatalog,
    entities: &[PersistentId],
    plans: &[PagePlan<'_>],
) -> Result<HashSet<PersistentId>, String> {
    let mut known = HashSet::new();
    for id in entities {
        if !known.insert(*id) {
            return Err(format!("entity {:#x} is recorded twice", id.to_bits()));
        }
    }

    let mut scattered = HashSet::new();
    let mut held: HashMap<PersistentId, Held> = HashMap::new();
    for plan in plans {
        let mut page = Held::default();
        for (index, (_, loaded)) in plan.columns.iter().enumerate() {
            let domain = match loaded {
                Loaded::Rust(reg) => world.domain_of(ComponentKey::Rust(reg.type_id)),
                Loaded::Declared(load) => Some(load.domain),
            };
            let Some(domain) = domain else {
                return Err(format!(
                    "component `{}` is not registered in this world",
                    loaded.name()
                ));
            };
            if plan.columns[..index]
                .iter()
                .any(|(_, known)| known.key() == loaded.key())
            {
                return Err(format!(
                    "component `{}` appears twice in one page",
                    loaded.name()
                ));
            }
            page.keys.push(loaded.key());
            // One moved after the rows are placed takes part in none of them.
            if !loaded.changes_domain() {
                page.domains[domain.index()] = true;
            }
        }
        let mut in_page = HashSet::new();
        for id in plan.rows {
            if !known.contains(id) {
                return Err(format!(
                    "a page holds entity {:#x}, which the record does not list",
                    id.to_bits()
                ));
            }
            if !in_page.insert(*id) {
                return Err(format!(
                    "entity {:#x} has two rows in one page",
                    id.to_bits()
                ));
            }
            let held = held.entry(*id).or_default();
            if let Some(at) = page.keys.iter().position(|key| held.keys.contains(key)) {
                return Err(format!(
                    "entity {:#x} holds `{}` in two pages",
                    id.to_bits(),
                    plan.columns[at].1.name()
                ));
            }
            held.keys.extend(&page.keys);
            for (held, named) in held.domains.iter_mut().zip(page.domains) {
                if *held && named {
                    scattered.insert(*id);
                }
                *held |= named;
            }
        }
    }
    Ok(scattered)
}

/// What a page, or the pages of one entity read so far, hold.
#[derive(Default)]
struct Held {
    keys: Vec<ComponentKey>,
    /// Whether a component of each domain is among them, by [`SemanticDomain::index`].
    domains: [bool; SemanticDomain::COUNT],
}
