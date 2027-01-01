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

//! What a game says of an asset kind it declares: its Ergon name, its icon and
//! its plural, each left out or given in any order.

use khora_sdk::khora_core::asset::{kinds, AssetKind, AssetKindRegistration};
use khora_sdk::khora_core::ui::editor::Icon;

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind, which scripts hold as `LootTable`.
    pub const LOOT_TABLE = "loot_table", ergon = "LootTable"
);

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind no script holds.
    pub const LOOT_NOTE = "loot_note"
);

/// A kind a game declares with the macro is registered: found by its
/// name, by its Ergon name if it has one, and among every kind.
#[test]
fn a_game_kind_declared_by_the_macro_is_registered() {
    assert_eq!(LOOT_TABLE.name(), "loot_table");
    assert_eq!(AssetKind::named("loot_table"), Some(LOOT_TABLE));
    assert_eq!(LOOT_TABLE.ergon_name(), Some("LootTable"));
    assert_eq!(AssetKind::from_ergon_name("LootTable"), Some(LOOT_TABLE));
    assert_eq!(AssetKind::named("loot_note"), Some(LOOT_NOTE));
    assert_eq!(LOOT_NOTE.ergon_name(), None);
    let all = AssetKind::all();
    assert!(all.contains(&LOOT_TABLE) && all.contains(&LOOT_NOTE));
    assert!(all.contains(&kinds::MESH));
}

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind with a look: a cube, listed as "Rocks".
    pub const ROCK = "rock", ergon = "Rock", icon = Cube, plural = "Rocks"
);

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind with a look, its keys in the other order and no Ergon name.
    pub const PEBBLE = "pebble", plural = "Pebbles", icon = Image
);

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind with an icon and no plural.
    pub const GRAVEL = "gravel", icon = Zap
);

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind with a plural and no icon.
    pub const DUNE = "dune", ergon = "Dune", plural = "Dunes",
);

/// A kind declares its icon and its plural with the macro, in either
/// order, with or without an Ergon name.
#[test]
fn a_kind_declares_its_icon_and_plural() {
    assert_eq!(ROCK.icon(), Icon::Cube);
    assert_eq!(ROCK.plural(), Some("Rocks"));
    assert_eq!(ROCK.ergon_name(), Some("Rock"));
    assert_eq!(PEBBLE.icon(), Icon::Image);
    assert_eq!(PEBBLE.plural(), Some("Pebbles"));
    assert_eq!(PEBBLE.ergon_name(), None);
    let registered: Vec<(&str, Option<Icon>, Option<&str>)> =
        khora_sdk::inventory::iter::<AssetKindRegistration>
            .into_iter()
            .filter(|registration| [ROCK, PEBBLE].contains(&registration.kind))
            .map(|registration| {
                (
                    registration.kind.name(),
                    registration.icon,
                    registration.plural,
                )
            })
            .collect();
    assert!(
        registered.contains(&("rock", Some(Icon::Cube), Some("Rocks")))
            && registered.contains(&("pebble", Some(Icon::Image), Some("Pebbles"))),
        "the registrations carry the look: {registered:?}"
    );
}

/// A game kind that declares no look shows the box and has no plural;
/// each key of the look stands on its own.
#[test]
fn a_game_kind_without_a_look_shows_the_box() {
    assert_eq!(LOOT_NOTE.icon(), Icon::Box);
    assert_eq!(LOOT_NOTE.plural(), None);
    assert_eq!(LOOT_TABLE.icon(), Icon::Box);
    assert_eq!(LOOT_TABLE.plural(), None);
    assert_eq!(GRAVEL.icon(), Icon::Zap);
    assert_eq!(GRAVEL.plural(), None);
    assert_eq!(DUNE.icon(), Icon::Box);
    assert_eq!(DUNE.plural(), Some("Dunes"));
}
