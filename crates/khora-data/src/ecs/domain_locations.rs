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

//! The `DomainLocations`: an entity's row in each semantic domain.

use crate::ecs::{page::PageIndex, SemanticDomain};

/// What an unused slot holds: no page has this id.
const NO_ROW: PageIndex = PageIndex {
    page_id: u32::MAX,
    row_index: 0,
};

/// An entity's row in each semantic domain, held inline: one slot per domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainLocations {
    /// The row of each domain, by [`SemanticDomain::index`]; an unused slot holds page `u32::MAX`.
    slots: [PageIndex; SemanticDomain::COUNT],
}

impl Default for DomainLocations {
    /// Creates locations naming no row in any domain.
    fn default() -> Self {
        Self {
            slots: [NO_ROW; SemanticDomain::COUNT],
        }
    }
}

impl DomainLocations {
    /// Returns the row in `domain`, `None` when there is none.
    #[inline]
    pub(crate) fn get(&self, domain: SemanticDomain) -> Option<PageIndex> {
        let at = self.slots[domain.index()];
        (at.page_id != NO_ROW.page_id).then_some(at)
    }

    /// Sets the row in `domain`, replacing the one it had.
    pub(crate) fn insert(&mut self, domain: SemanticDomain, at: PageIndex) {
        debug_assert_ne!(at.page_id, NO_ROW.page_id, "the page id of an unused slot");
        self.slots[domain.index()] = at;
    }

    /// Forgets the row in `domain` and returns it, `None` when there was none.
    pub(crate) fn remove(&mut self, domain: SemanticDomain) -> Option<PageIndex> {
        let had = self.get(domain);
        self.slots[domain.index()] = NO_ROW;
        had
    }

    /// Returns whether there is a row in `domain`.
    pub(crate) fn contains(&self, domain: SemanticDomain) -> bool {
        self.get(domain).is_some()
    }

    /// Returns each domain that has a row, with it, in [`SemanticDomain::index`] order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (SemanticDomain, PageIndex)> + '_ {
        SemanticDomain::ALL
            .into_iter()
            .filter_map(|domain| Some((domain, self.get(domain)?)))
    }

    /// Points every domain whose row is `from` at `to`; the others keep theirs.
    pub(crate) fn repoint(&mut self, from: PageIndex, to: PageIndex) {
        for slot in &mut self.slots {
            if *slot == from {
                *slot = to;
            }
        }
    }

    /// Returns the number of domains that have a row.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.iter().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row `row_index` of page `page_id`.
    fn row(page_id: u32, row_index: u32) -> PageIndex {
        PageIndex { page_id, row_index }
    }

    #[test]
    fn a_new_one_has_no_row_in_any_domain() {
        let locations = DomainLocations::default();
        for domain in SemanticDomain::ALL {
            assert_eq!(locations.get(domain), None, "{domain:?}");
            assert!(!locations.contains(domain), "{domain:?}");
        }
        assert_eq!(locations.len(), 0);
        assert_eq!(locations.iter().next(), None);
    }

    #[test]
    fn an_inserted_row_is_read_back_in_its_domain_alone() {
        for domain in SemanticDomain::ALL {
            let mut locations = DomainLocations::default();
            // Page 0, row 0 is a row like any other, not an empty slot.
            locations.insert(domain, row(0, 0));
            for other in SemanticDomain::ALL {
                let expected = (other == domain).then_some(row(0, 0));
                assert_eq!(locations.get(other), expected, "{domain:?}, read {other:?}");
                assert_eq!(locations.contains(other), other == domain);
            }
            assert_eq!(locations.len(), 1);
        }
    }

    #[test]
    fn inserting_again_replaces_the_row() {
        let mut locations = DomainLocations::default();
        locations.insert(SemanticDomain::Render, row(1, 2));
        locations.insert(SemanticDomain::Render, row(3, 4));
        assert_eq!(locations.get(SemanticDomain::Render), Some(row(3, 4)));
        assert_eq!(locations.len(), 1);
    }

    #[test]
    fn a_removed_row_is_returned_once_and_the_others_stay() {
        let mut locations = DomainLocations::default();
        locations.insert(SemanticDomain::Spatial, row(1, 2));
        locations.insert(SemanticDomain::Script, row(3, 4));

        assert_eq!(locations.remove(SemanticDomain::Spatial), Some(row(1, 2)));
        assert_eq!(locations.remove(SemanticDomain::Spatial), None);
        assert_eq!(locations.remove(SemanticDomain::Audio), None);

        assert!(!locations.contains(SemanticDomain::Spatial));
        assert_eq!(locations.get(SemanticDomain::Script), Some(row(3, 4)));
        assert_eq!(locations.len(), 1);
    }

    #[test]
    fn iteration_follows_the_domain_order_whatever_the_insertion_order() {
        let mut locations = DomainLocations::default();
        locations.insert(SemanticDomain::Script, row(5, 0));
        locations.insert(SemanticDomain::Spatial, row(9, 1));
        locations.insert(SemanticDomain::Audio, row(7, 2));

        let seen: Vec<(SemanticDomain, PageIndex)> = locations.iter().collect();
        assert_eq!(
            seen,
            vec![
                (SemanticDomain::Spatial, row(9, 1)),
                (SemanticDomain::Audio, row(7, 2)),
                (SemanticDomain::Script, row(5, 0)),
            ]
        );
    }

    #[test]
    fn repointing_moves_every_domain_on_the_row_and_no_other() {
        let mut locations = DomainLocations::default();
        locations.insert(SemanticDomain::Spatial, row(1, 2));
        locations.insert(SemanticDomain::Render, row(1, 2));
        // The same row number in another page, and another row of the same page.
        locations.insert(SemanticDomain::Audio, row(2, 2));
        locations.insert(SemanticDomain::Physics, row(1, 3));

        locations.repoint(row(1, 2), row(8, 0));

        assert_eq!(locations.get(SemanticDomain::Spatial), Some(row(8, 0)));
        assert_eq!(locations.get(SemanticDomain::Render), Some(row(8, 0)));
        assert_eq!(locations.get(SemanticDomain::Audio), Some(row(2, 2)));
        assert_eq!(locations.get(SemanticDomain::Physics), Some(row(1, 3)));
        assert_eq!(locations.get(SemanticDomain::Ui), None);
        assert_eq!(locations.len(), 4);

        let before = locations;
        locations.repoint(row(40, 40), row(41, 41));
        assert_eq!(locations, before, "no domain was on that row");
    }

    #[test]
    fn it_takes_eight_bytes_per_domain() {
        assert_eq!(std::mem::size_of::<DomainLocations>(), 48);
    }
}
