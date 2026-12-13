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

//! [`Copies`]: the device copies a make reads by uuid, those made in its pass and not landed yet among them.

use khora_core::asset::{AssetHandle, AssetUUID, Stored};
use khora_core::sync::RwLockExt;

use crate::assets::AssetStore;
use crate::residency::runner::{MadeWith, PendingCopies, Ticket};

/// The device copies a make reads: each copy made earlier in its pass by its ticket, any other in the store.
pub struct Copies<'a> {
    store: &'a AssetStore,
    /// The dependencies made earlier in the pass, each with its ticket.
    pending: Vec<(AssetUUID, Ticket)>,
}

impl<'a> Copies<'a> {
    /// Returns the copies `store` holds: what a make on the frame reads.
    pub fn of(store: &'a AssetStore) -> Self {
        Self {
            store,
            pending: Vec::new(),
        }
    }

    /// Returns the copies a make on `with` reads: those `with` names by a ticket, the store's for the others.
    pub(crate) fn made_with(store: &'a AssetStore, with: &MadeWith) -> Self {
        let pending = with
            .iter()
            .filter_map(|(uuid, generation)| {
                Ticket::in_place_of(*generation).map(|ticket| (*uuid, ticket))
            })
            .collect();
        Self { store, pending }
    }

    /// Returns the store the copies are held in.
    pub fn store(&self) -> &'a AssetStore {
        self.store
    }

    /// Returns the copy of `uuid` the make is made on: the one made in its pass, else the store's.
    pub fn get<T: Stored>(&self, uuid: AssetUUID) -> Option<AssetHandle<T>> {
        match self.ticket_of(uuid) {
            Some(ticket) => self.store.ledger::<PendingCopies<T>>().get(ticket),
            None => self.store.store::<T>().read_recovered().get(&uuid).cloned(),
        }
    }

    /// Returns the ticket of the copy of `uuid` made earlier in the pass, if it was.
    pub(crate) fn ticket_of(&self, uuid: AssetUUID) -> Option<Ticket> {
        self.pending
            .iter()
            .find(|(pending, _)| *pending == uuid)
            .map(|(_, ticket)| *ticket)
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{AssetHandle, AssetUUID, Stored};
    use khora_core::sync::RwLockExt;

    use super::Copies;
    use crate::assets::AssetStore;

    /// A copy a test stores and reads back by its value.
    #[derive(Debug, PartialEq, Eq)]
    struct Swatch(u32);

    impl Stored for Swatch {}

    #[test]
    fn the_copies_of_a_store_are_the_copies_it_holds() {
        let store = AssetStore::new();
        let (held, absent) = (
            AssetUUID::new_v5("swatch/held"),
            AssetUUID::new_v5("swatch/absent"),
        );
        store
            .store::<Swatch>()
            .write_recovered()
            .insert(held, AssetHandle::new(Swatch(7)));

        let copies = Copies::of(&store);

        assert_eq!(copies.get::<Swatch>(held).map(|copy| copy.0), Some(7));
        assert!(
            copies.get::<Swatch>(absent).is_none(),
            "no copy for a uuid the store lacks"
        );
    }
}
