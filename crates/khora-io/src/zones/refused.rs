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

//! Why a zone was not opened.

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;

/// Why a zone was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneRefused {
    /// It is open, or being opened.
    AlreadyOpen {
        /// The zone.
        zone: ZoneId,
    },
    /// What was done in the zone is kept over another level.
    OtherLevel {
        /// The zone.
        zone: ZoneId,
        /// The level it was opened from.
        kept: AssetUUID,
    },
    /// The game was given nowhere to read levels from.
    NoLevels,
}

impl std::fmt::Display for ZoneRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyOpen { zone } => write!(f, "{zone:?} is open, or being opened"),
            Self::OtherLevel { zone, kept } => {
                write!(f, "what was done in {zone:?} is kept over the level {kept}")
            }
            Self::NoLevels => f.write_str("the game was given nowhere to read levels from"),
        }
    }
}

impl std::error::Error for ZoneRefused {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each reason names what it is about.
    #[test]
    fn a_refusal_says_what_it_is_about() {
        let (zone, kept) = (ZoneId::named("crypt"), AssetUUID::new_v5("crypt.kscene"));
        let other = ZoneRefused::OtherLevel { zone, kept }.to_string();
        let open = ZoneRefused::AlreadyOpen { zone }.to_string();
        let nowhere = ZoneRefused::NoLevels.to_string();

        assert!(other.contains(&kept.to_string()), "{other}");
        assert!(open.contains("open"), "{open}");
        assert!(nowhere.contains("level"), "{nowhere}");
    }
}
