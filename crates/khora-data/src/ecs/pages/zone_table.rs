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

//! The zones a world's entities are of, each under a number short enough for every entity.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use khora_core::ecs::ZoneId;

/// A zone by its number in one world's [`ZoneTable`], or the game.
///
/// Four bytes, which an entity's slot has to spare; the name would grow each slot by a quarter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ZoneNumber(Option<NonZeroU32>);

/// The zones entities of a world have been of, and how many live ones each holds.
#[derive(Debug, Clone, Default)]
pub(crate) struct ZoneTable {
    numbers: BTreeMap<ZoneId, ZoneNumber>,
    /// Each zone by its number, the first being 1. A number is one zone's for good.
    held: Vec<(ZoneId, usize)>,
}

impl ZoneTable {
    /// Returns the number of `zone`, given one now if it has none; the game's for `None`.
    pub(crate) fn number(&mut self, zone: Option<ZoneId>) -> ZoneNumber {
        let Some(zone) = zone else {
            return ZoneNumber::default();
        };
        *self.numbers.entry(zone).or_insert_with(|| {
            self.held.push((zone, 0));
            ZoneNumber(NonZeroU32::new(self.held.len() as u32))
        })
    }

    /// Returns the zone `number` is of, `None` for the game.
    #[inline]
    pub(crate) fn zone(&self, number: ZoneNumber) -> Option<ZoneId> {
        let at = number.0?.get() as usize - 1;
        self.held.get(at).map(|(zone, _)| *zone)
    }

    /// Counts `more` live entities in the zone `number`; the game's are not counted.
    pub(crate) fn gain(&mut self, number: ZoneNumber, more: usize) {
        if let Some(number) = number.0 {
            self.held[number.get() as usize - 1].1 += more;
        }
    }

    /// Counts `fewer` live entities in the zone `number`; the game's are not counted.
    pub(crate) fn lose(&mut self, number: ZoneNumber, fewer: usize) {
        if let Some(number) = number.0 {
            self.held[number.get() as usize - 1].1 -= fewer;
        }
    }

    /// Returns how many live entities `zone` holds.
    pub(crate) fn count(&self, zone: ZoneId) -> usize {
        let number = self.numbers.get(&zone).and_then(|number| number.0);
        number.map_or(0, |number| self.held[number.get() as usize - 1].1)
    }

    /// Returns the zones that hold a live entity, sorted, each with how many.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (ZoneId, usize)> + '_ {
        let zones = self.numbers.keys();
        zones
            .map(|zone| (*zone, self.count(*zone)))
            .filter(|(_, count)| *count > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_keeps_its_number_and_only_those_with_someone_are_listed() {
        let (cave, forest) = (ZoneId::named("cave"), ZoneId::named("forest"));
        let mut table = ZoneTable::default();
        let game = table.number(None);
        let first = table.number(Some(forest));
        let second = table.number(Some(cave));
        table.gain(game, 9);
        table.gain(first, 2);
        table.gain(second, 1);
        assert_eq!((table.zone(game), table.zone(first)), (None, Some(forest)));
        assert_eq!((table.count(forest), table.count(cave)), (2, 1));

        table.lose(first, 2);
        assert_eq!(table.iter().collect::<Vec<_>>(), [(cave, 1)]);
        assert_eq!(table.number(Some(forest)), first);
    }

    #[test]
    fn an_entity_slot_has_room_for_its_zone() {
        use crate::ecs::domain_locations::DomainLocations;
        use crate::ecs::entity::EntityMetadata;
        assert_eq!(
            size_of::<Option<EntityMetadata>>(),
            size_of::<Option<DomainLocations>>() + 4
        );
    }
}
