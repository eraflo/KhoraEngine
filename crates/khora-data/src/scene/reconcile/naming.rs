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

//! Which entity of the world each entity of a record is.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use crate::ecs::World;

/// Where each member of a stamp laid under a root is, whatever the root.
#[derive(Debug, Clone, Default)]
pub(in crate::scene) struct Slots {
    /// Each member's innermost imprint root, as laid, and its own id in that stamp.
    pub(in crate::scene) of: HashMap<PersistentId, (PersistentId, PersistentId)>,
}

impl Slots {
    /// Returns the root of each imprint nested in the one laid under `laid`, as laid.
    pub(in crate::scene) fn nested(&self, laid: PersistentId) -> HashSet<PersistentId> {
        let roots = self.of.values().map(|(root, _)| *root);
        roots.filter(|root| *root != laid).collect()
    }

    /// Returns the id the member `id`, laid under `from`, has under `to`.
    fn under(&self, id: PersistentId, from: PersistentId, to: PersistentId) -> PersistentId {
        if id == from {
            return to;
        }
        match self.of.get(&id) {
            Some((root, slot)) => PersistentId::within(self.under(*root, from, to), *slot),
            None => id,
        }
    }
}

/// Which entity of the world each entity of a record is, by their identities.
pub(in crate::scene) struct Naming<'s> {
    imprint: Option<Imprinted<'s>>,
}

impl<'s> Naming<'s> {
    /// Returns the naming of a record whose ids are the world's.
    pub(in crate::scene) fn same() -> Self {
        Self { imprint: None }
    }

    /// Returns the naming of a record laid under `laid`, for the imprint rooted at `root`.
    pub(in crate::scene) fn under(
        slots: &'s Slots,
        laid: PersistentId,
        root: PersistentId,
    ) -> Self {
        Self {
            imprint: Some(Imprinted {
                slots,
                laid,
                root,
                there: RefCell::default(),
                back: OnceCell::new(),
            }),
        }
    }

    /// Returns the world's id of the record's entity `id`.
    pub(in crate::scene) fn there(&self, id: PersistentId) -> PersistentId {
        match &self.imprint {
            Some(imprint) => *(imprint.there.borrow_mut())
                .entry(id)
                .or_insert_with(|| imprint.slots.under(id, imprint.laid, imprint.root)),
            None => id,
        }
    }

    /// Returns the record's id of the world's entity `id`; its own when the record lacks it.
    pub(super) fn here(&self, id: PersistentId) -> PersistentId {
        let Some(imprint) = &self.imprint else {
            return id;
        };
        if id == imprint.root {
            return imprint.laid;
        }
        let back = imprint.back.get_or_init(|| {
            let slots = imprint.slots.of.keys();
            slots.map(|member| (self.there(*member), *member)).collect()
        });
        back.get(&id).copied().unwrap_or(id)
    }

    /// Returns whether the record's entity `id` is asleep in `world`.
    pub(super) fn is_asleep(&self, id: PersistentId, world: &World) -> bool {
        world.sleeper_known_as(self.there(id)).is_some()
    }

    /// Returns whether the record's entity `id` is the imprint's, not one the world put among it.
    pub(super) fn is_of_the_record(&self, id: PersistentId) -> bool {
        (self.imprint.as_ref())
            .is_none_or(|imprint| imprint.laid == id || imprint.slots.of.contains_key(&id))
    }

    /// Returns whether where the record's entity `id` hangs is the scene's business alone.
    pub(super) fn is_placed_by_the_scene(&self, id: PersistentId) -> bool {
        self.imprint
            .as_ref()
            .is_some_and(|imprint| imprint.laid == id)
    }
}

/// A record of an imprint laid under one root, read for the imprint of another.
struct Imprinted<'s> {
    slots: &'s Slots,
    /// The root the record was laid under.
    laid: PersistentId,
    /// The root of the imprint in the world.
    root: PersistentId,
    /// The world's id of each of the record's entities asked for so far: each is a digest.
    there: RefCell<HashMap<PersistentId, PersistentId>>,
    /// The record's id of each entity of the imprint, once one is asked for.
    back: OnceCell<HashMap<PersistentId, PersistentId>>,
}
