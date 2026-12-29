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

//! The identity of a zone: one opening of a level in a running world.

use serde::{Deserialize, Serialize};

use super::PersistentId;
use crate::asset::AssetUUID;

/// Which zone of a world an entity is of: one opening of a level.
///
/// The same level, or the same name, gives the same zone in every process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ZoneId(PersistentId);

impl ZoneId {
    /// Returns the zone `level` opens as when no name is given to it.
    ///
    /// Its identity is the one named `level:` and the level's uuid, hyphenated.
    pub fn of_level(level: AssetUUID) -> Self {
        Self(PersistentId::named(&format!("level:{level}")))
    }

    /// Returns the zone named `text`: another opening of a level.
    ///
    /// Its identity is the one named `zone:` and `text`, never a level's own.
    pub fn named(text: &str) -> Self {
        Self(PersistentId::named(&format!("zone:{text}")))
    }

    /// Returns the identity this zone's entities are keyed within.
    pub fn as_id(self) -> PersistentId {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A saved game names its zones: these values are fixed for ever.
    #[test]
    fn a_zone_id_is_the_same_in_every_process() {
        let level = AssetUUID::from_bytes([
            0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0x6f, 0x40, 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7,
            0xf8, 0x09,
        ]);
        let pinned = [
            (ZoneId::of_level(level), 0x520c_f4b4_7002_52e6),
            (ZoneId::named("dungeon"), 0x1b0c_6fe7_6c63_50e9),
            (ZoneId::named(""), 0x520f_6217_8ba6_545a),
        ];
        for (zone, bits) in pinned {
            assert_eq!(zone.as_id(), PersistentId::from_bits(bits), "{zone:?}");
        }
        assert_eq!(ZoneId::of_level(level), ZoneId::of_level(level));
    }

    /// Whatever text a game gives, an opening it names is no level's own.
    #[test]
    fn no_name_gives_the_zone_of_a_level() {
        let level = AssetUUID::new_v5("levels/dungeon.scene");
        let zone = ZoneId::of_level(level);
        for text in [
            level.to_string(),
            format!("level:{level}"),
            "levels/dungeon.scene".to_owned(),
        ] {
            assert_ne!(ZoneId::named(&text), zone, "{text:?}");
        }
        let other = AssetUUID::new_v5("levels/tower.scene");
        assert_ne!(ZoneId::of_level(other), zone);
        assert_ne!(ZoneId::named("a"), ZoneId::named("b"));
    }

    /// A save writes a zone, and an earlier or a later session reads it.
    #[test]
    fn a_zone_id_is_written_and_read_back() {
        let zone = ZoneId::named("dungeon");
        let written = serde_json::to_string(&zone).expect("written");
        assert_eq!(
            serde_json::from_str::<ZoneId>(&written).expect("read"),
            zone
        );
    }
}
