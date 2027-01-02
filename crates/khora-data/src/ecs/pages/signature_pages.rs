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

//! The pages of one signature, by whose rows they hold.

use khora_core::ecs::ZoneId;

use super::page_group::PageGroup;

/// The pages of one signature in one domain, one per [`PageGroup`] that has rows.
#[derive(Debug, Clone, Default)]
pub(crate) struct SignaturePages {
    /// The page of the entities of no zone.
    game: Option<u32>,
    /// The page the zones with few rows share.
    shared: Option<u32>,
    /// The page of each zone that has its own, sorted by zone.
    own: Vec<(ZoneId, u32)>,
}

impl SignaturePages {
    /// Returns the page of `group`.
    pub(crate) fn of(&self, group: PageGroup) -> Option<u32> {
        match group {
            PageGroup::Game => self.game,
            PageGroup::Shared => self.shared,
            PageGroup::Own(zone) => self.at(zone).ok().map(|at| self.own[at].1),
        }
    }

    /// Returns whose page a new row of `zone` goes on.
    pub(crate) fn group_for(&self, zone: Option<ZoneId>) -> PageGroup {
        match zone {
            None => PageGroup::Game,
            Some(zone) if self.at(zone).is_ok() => PageGroup::Own(zone),
            Some(_) => PageGroup::Shared,
        }
    }

    /// Makes `page_id` the page of `group`, or leaves it without one.
    pub(crate) fn set(&mut self, group: PageGroup, page_id: Option<u32>) {
        match group {
            PageGroup::Game => self.game = page_id,
            PageGroup::Shared => self.shared = page_id,
            PageGroup::Own(zone) => match (self.at(zone), page_id) {
                (Ok(at), Some(page_id)) => self.own[at].1 = page_id,
                (Ok(at), None) => _ = self.own.remove(at),
                (Err(at), Some(page_id)) => self.own.insert(at, (zone, page_id)),
                (Err(_), None) => {}
            },
        }
    }

    /// Returns whether no group has a page.
    pub(crate) fn is_empty(&self) -> bool {
        self.game.is_none() && self.shared.is_none() && self.own.is_empty()
    }

    /// Returns where `zone`'s own page is, or would be.
    fn at(&self, zone: ZoneId) -> Result<usize, usize> {
        self.own.binary_search_by_key(&zone, |(zone, _)| *zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::zone::zone;

    #[test]
    fn a_zone_writes_on_its_own_page_once_it_has_one() {
        let (one, other) = (zone(1), zone(2));
        let mut pages = SignaturePages::default();
        assert_eq!(pages.group_for(None), PageGroup::Game);
        assert_eq!(pages.group_for(Some(one)), PageGroup::Shared);
        for (group, id) in [(PageGroup::Own(one), 4), (PageGroup::Shared, 5)] {
            pages.set(group, Some(id));
            assert_eq!(pages.of(group), Some(id));
        }
        assert_eq!(pages.group_for(Some(one)), PageGroup::Own(one));
        assert_eq!(pages.group_for(Some(other)), PageGroup::Shared);

        pages.set(PageGroup::Own(one), None);
        assert_eq!(pages.group_for(Some(one)), PageGroup::Shared);
        assert!(!pages.is_empty());
        pages.set(PageGroup::Shared, None);
        assert!(pages.is_empty());
    }
}
