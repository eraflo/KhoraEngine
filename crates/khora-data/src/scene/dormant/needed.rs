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

//! All that a load needs and cannot have, told at once.

use khora_core::asset::AssetUUID;

use super::zones_left::{sheet_of, without_levels};
use super::Needs;
use crate::scene::save::GameToOpen;
use crate::scene::stamp::{missing_among, Without};
use crate::scene::zone::read_level;
use crate::scene::{read_scene_file, SaveFile, SheetKey, StampSource};

/// Returns every stamp and level that loading `game`, whose file holds `save`, needs and lacks,
/// but those of `without`.
///
/// One that cannot be read for another reason tells nothing here: its load does.
pub(in crate::scene) fn missing_of_a_game(
    save: &SaveFile,
    game: &GameToOpen<'_>,
    without: &Needs,
    stamps: &dyn StampSource,
) -> Vec<AssetUUID> {
    let is_left = |level| without.contains(&level) && read_level(game.levels, level).is_err();
    let left = without_levels(
        save,
        is_left,
        &Without::new(stamps, without.iter().copied()),
    );
    let left = left.map(|(save, _)| save);
    let save = left.as_deref().unwrap_or(save);
    let mut missing = Needs::new();
    let own = game.level.and_then(|(_, file)| read_scene_file(file).ok());
    let mut records: Vec<_> = own.into_iter().collect();
    let mut keys = vec![SheetKey::Game];
    for saved in save.zones.iter().filter(|saved| saved.is_open) {
        keys.push(SheetKey::Zone(saved.zone));
        match read_level(game.levels, saved.level) {
            Ok((_, record)) => records.push(record),
            Err(_) => missing.extend([saved.level]),
        }
    }
    let linked = records.iter().flat_map(|record| &record.imprints);
    let mut linked: Vec<AssetUUID> = linked.map(|imprint| imprint.stamp).collect();
    let sheets = keys.into_iter().filter_map(|key| sheet_of(save, key).ok());
    linked.extend(sheets.flat_map(|sheet| {
        let imprints = sheet.imprints.into_iter();
        imprints.map(|imprint| imprint.stamp)
    }));
    missing.extend(missing_among(linked, stamps));
    missing.difference(without).copied().collect()
}
