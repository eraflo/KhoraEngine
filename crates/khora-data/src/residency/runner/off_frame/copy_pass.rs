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

//! [`CopyPass`]: one unit of a copies kind, a filed copy and the dependents chained on what it made.

use std::any::TypeId;
use std::collections::HashSet;

use khora_core::asset::AssetUUID;

use crate::residency::runner::{CopyDevice, Ticket};

/// One unit of a copies kind: the filed copy, then each dependent chained on a copy made in it.
///
/// Its copies are staged together and land in order at one boundary.
pub struct CopyPass {
    /// The device the pass makes its copies on.
    device: TypeId,
    /// The copies made in the pass, in order, each with its ticket.
    made: Vec<(AssetUUID, Ticket)>,
    /// The copies made or chained in the pass, each once.
    taken: HashSet<AssetUUID>,
}

impl CopyPass {
    /// Returns an empty pass on the device `D`.
    pub(crate) fn on<D: CopyDevice>() -> Self {
        Self {
            device: TypeId::of::<D>(),
            made: Vec::new(),
            taken: HashSet::new(),
        }
    }

    /// Returns whether the pass makes its copies on the device `D`.
    ///
    /// Two devices may share a class: only the pass's own drains what it chains.
    pub fn is_on<D: CopyDevice>(&self) -> bool {
        self.device == TypeId::of::<D>()
    }

    /// Takes the copy of `uuid` into the pass; returns `false` if it was already.
    pub(crate) fn take(&mut self, uuid: AssetUUID) -> bool {
        self.taken.insert(uuid)
    }

    /// Lets the copy of `uuid` be taken again: it was not chained, and may be once more is made.
    pub(crate) fn forget(&mut self, uuid: AssetUUID) {
        self.taken.remove(&uuid);
    }

    /// Records that the copy of `uuid` was made in the pass, under `ticket`.
    pub(crate) fn made(&mut self, uuid: AssetUUID, ticket: Ticket) {
        self.made.push((uuid, ticket));
    }

    /// Returns the ticket of the copy of `uuid`, if it was made in the pass.
    pub(crate) fn ticket_of(&self, uuid: AssetUUID) -> Option<Ticket> {
        self.made
            .iter()
            .find(|(made, _)| *made == uuid)
            .map(|(_, ticket)| *ticket)
    }

    /// Returns the copy made `index`-th in the pass.
    pub(crate) fn made_at(&self, index: usize) -> Option<AssetUUID> {
        self.made.get(index).map(|(uuid, _)| *uuid)
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;

    use super::CopyPass;
    use crate::gpu::Gpu;
    use crate::residency::Ticket;

    #[test]
    fn a_pass_takes_each_copy_once_and_names_what_it_made() {
        let mut pass = CopyPass::on::<Gpu>();
        let (made, other) = (
            AssetUUID::new_v5("pass/made"),
            AssetUUID::new_v5("pass/other"),
        );
        assert!(pass.is_on::<Gpu>());
        assert!(pass.take(made));
        assert!(!pass.take(made), "a copy was taken twice");
        let ticket = Ticket::next();
        pass.made(made, ticket);
        assert_eq!(pass.ticket_of(made), Some(ticket));
        assert_eq!(pass.ticket_of(other), None);
        assert_eq!(pass.made_at(0), Some(made));
        assert_eq!(pass.made_at(1), None);
    }
}
