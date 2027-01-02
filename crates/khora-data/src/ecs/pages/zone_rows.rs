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

//! How many live rows of each zone a page holds.

use khora_core::ecs::ZoneId;

/// How many live rows of each zone a page holds, the zones sorted, none at zero.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ZoneRows(Vec<(ZoneId, usize)>);

impl ZoneRows {
    /// Returns how many rows are of `zone`.
    pub(crate) fn of(&self, zone: ZoneId) -> usize {
        self.at(zone).map_or(0, |at| self.0[at].1)
    }

    /// Counts one more row of `zone`, and returns how many it has.
    pub(crate) fn gain(&mut self, zone: ZoneId) -> usize {
        self.gain_many(zone, 1)
    }

    /// Counts `more` rows of `zone`, at least one, and returns how many it has.
    pub(crate) fn gain_many(&mut self, zone: ZoneId, more: usize) -> usize {
        debug_assert_ne!(more, 0, "no zone is kept at zero");
        let at = self.at(zone).unwrap_or_else(|at| {
            self.0.insert(at, (zone, 0));
            at
        });
        self.0[at].1 += more;
        self.0[at].1
    }

    /// Counts one row of `zone` less, and returns how many are left.
    pub(crate) fn lose(&mut self, zone: ZoneId) -> usize {
        let Ok(at) = self.at(zone) else {
            debug_assert!(false, "{zone:?} has no row to lose");
            return 0;
        };
        self.0[at].1 -= 1;
        let left = self.0[at].1;
        if left == 0 {
            self.0.remove(at);
        }
        left
    }

    /// Returns the zones with a row, sorted.
    #[cfg(test)]
    pub(crate) fn zones(&self) -> impl Iterator<Item = ZoneId> + '_ {
        self.0.iter().map(|(zone, _)| *zone)
    }

    /// Returns where `zone` is, or would be.
    fn at(&self, zone: ZoneId) -> Result<usize, usize> {
        self.0.binary_search_by_key(&zone, |(zone, _)| *zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::zone::zone;

    #[test]
    fn a_zone_is_counted_from_its_first_row_to_its_last() {
        let mut rows = ZoneRows::default();
        for (n, count) in [(2, 1), (1, 1), (2, 2), (3, 1)] {
            assert_eq!(rows.gain(zone(n)), count);
        }
        assert_eq!([1, 2, 3, 4].map(|n| rows.of(zone(n))), [1, 2, 1, 0]);
        assert_eq!((rows.lose(zone(2)), rows.lose(zone(1))), (1, 0));
        let mut left = [zone(2), zone(3)];
        left.sort();
        assert_eq!(rows.zones().collect::<Vec<_>>(), left);
    }
}
