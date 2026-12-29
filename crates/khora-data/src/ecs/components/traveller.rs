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

//! What goes from zone to zone with the game: the player, a companion, a mount.

use khora_core::ecs::PersistentId;
use khora_macros::Component;

/// An entity of the game's own, whichever level it was placed in.
///
/// It leaves with no zone, and all beneath it goes along. The same name is the same
/// traveller: each level may hold its own `"player"`, and the game has one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Component)]
#[component(domain = Spatial)]
pub struct Traveller {
    /// What tells it from any other; empty, its own identity does.
    pub name: String,
}

impl Traveller {
    /// Returns the identity this traveller is known by, in every level and every session.
    ///
    /// The one its name gives, or `own`, its identity in the level it was placed in, without one.
    pub fn id(&self, own: PersistentId) -> PersistentId {
        if self.name.is_empty() {
            return own;
        }
        PersistentId::named(&format!("traveller:{}", self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Traveller {
        Traveller {
            name: name.to_owned(),
        }
    }

    /// Whatever identity each level gave it.
    #[test]
    fn a_named_traveller_has_the_identity_of_its_name() {
        let player = PersistentId::named("traveller:player");
        for own in [1, 2, 3].map(PersistentId::authored) {
            assert_eq!(named("player").id(own), player);
        }
        assert_ne!(named("horse").id(PersistentId::authored(1)), player);
    }

    #[test]
    fn a_traveller_without_a_name_keeps_its_own_identity() {
        for own in [PersistentId::authored(7), PersistentId::created(7)] {
            assert_eq!(Traveller::default().id(own), own);
        }
    }
}
