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

//! The pages of a record: read entity by entity, and built so.

use std::collections::HashMap;

use khora_core::ecs::PersistentId;

use crate::scene::record::SharedRecord;
use crate::scene::scene_record::PageRecord;
use crate::scene::scene_record::SceneRecord;

/// An entity's components in a record, by name, in its page's order.
pub(in crate::scene) type Components<'r> = Vec<(&'r str, &'r SharedRecord)>;

/// The components of an entity, each by its name.
pub(in crate::scene) type OwnedComponents = Vec<(String, SharedRecord)>;

/// Returns every entity of `record` that has components, with its components.
pub(in crate::scene) fn components_of(
    record: &SceneRecord,
) -> HashMap<PersistentId, Components<'_>> {
    let mut entities: HashMap<PersistentId, Components<'_>> = HashMap::new();
    for page in &record.pages {
        for (row, id) in page.rows.iter().enumerate() {
            let components = entities.entry(*id).or_default();
            for (name, column) in page.components.iter().zip(&page.columns) {
                if let Some(value) = column.get(row) {
                    components.push((name.as_str(), value));
                }
            }
        }
    }
    entities
}

/// Returns the component named `name` among `components`.
pub(in crate::scene) fn component<'r>(
    components: &Components<'r>,
    name: &str,
) -> Option<&'r SharedRecord> {
    components
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, value)| *value)
}

pub(in crate::scene) fn owned(components: &Components<'_>) -> OwnedComponents {
    components
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).clone()))
        .collect()
}

/// Pages being built, one per signature, in the order they are first met.
#[derive(Default)]
pub(in crate::scene) struct Pages {
    pub(in crate::scene) pages: Vec<PageRecord>,
    by_signature: HashMap<Vec<String>, usize>,
}

impl Pages {
    pub(in crate::scene) fn push(&mut self, id: PersistentId, mut components: OwnedComponents) {
        if components.is_empty() {
            return;
        }
        // Sorted, as a capture sorts a page's components: one signature, one
        // page, whichever order the components were gathered in.
        components.sort_by(|(a, _), (b, _)| a.cmp(b));
        let signature: Vec<String> = components.iter().map(|(name, _)| name.clone()).collect();
        let pages = &mut self.pages;
        let index = *self
            .by_signature
            .entry(signature)
            .or_insert_with_key(|signature| {
                pages.push(PageRecord {
                    components: signature.clone(),
                    rows: Vec::new(),
                    columns: vec![Vec::new(); signature.len()],
                });
                pages.len() - 1
            });
        let page = &mut self.pages[index];
        page.rows.push(id);
        for (column, (_, value)) in page.columns.iter_mut().zip(components) {
            column.push(value);
        }
    }
}
