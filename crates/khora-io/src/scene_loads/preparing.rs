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

//! How a load filed is read and prepared, off the frame.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ReservationHold;
use khora_core::lane::Lease;
use khora_core::scene::SceneFile;
use khora_core::util::panics::caught;
use khora_data::scene::loading::{
    LoadKind, PreparedLoad, ReadLoad, ReadZones, Refile, SceneLoadRequest, SceneLoading,
    SceneSource,
};
use khora_data::scene::{
    prepare_save_with, prepare_with, prepare_zone_with, GameToOpen, LoadCatalog, LoadFailure,
    SceneLoadError, SceneRecord, StampSource, ZoneOpening,
};

use super::SceneLoadHub;
use crate::serialization::SerializationService;
use crate::zones::Kept;

impl SceneLoadHub {
    /// Prepares the saved game `game`, its sections read: whatever is wrong with it is told here.
    pub(super) fn prepare_game(
        &self,
        game: GameToOpen<'_>,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        stamps: &dyn StampSource,
    ) -> Result<ReadLoad, SceneLoadError> {
        let (prepared, left_out, mut zones) = prepare_save_with(catalog, hold, game, stamps)?;
        let sections = self.zones.sections().read(zones.sections);
        zones.sections = sections.map_err(SceneLoadError::Section)?;
        Ok(ReadLoad {
            prepared,
            left_out,
            zones: ReadZones::Game(Box::new(zones)),
        })
    }

    /// Reads and prepares what `request` loads against `catalog`, its ids held by `hold`.
    ///
    /// The stamps and levels the zone it opens goes without are left in `without`, whatever
    /// refuses it.
    fn prepare(
        &self,
        request: &SceneLoadRequest,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        without: &mut Vec<AssetUUID>,
    ) -> Result<ReadLoad, SceneLoadError> {
        let stamps = &*request.stamps;
        match &request.kind {
            LoadKind::Add(source) | LoadKind::Replace(source) => {
                let file = read(source)?;
                let prepared = SerializationService::prepare_file(&file, catalog, hold, stamps);
                let (prepared, left_out) = prepared?;
                Ok(ReadLoad {
                    prepared,
                    left_out,
                    zones: ReadZones::None,
                })
            }
            LoadKind::Game {
                save,
                level,
                levels,
                without,
            } => {
                let save = read(save)?;
                let level = level.as_ref();
                let level = level.map(|(id, file)| Ok::<_, LoadFailure>((*id, read(file)?)));
                let level = level.transpose()?;
                let game = GameToOpen {
                    save: &save,
                    level: level.as_ref().map(|(id, file)| (*id, file)),
                    levels: &**levels,
                    without,
                };
                self.prepare_game(game, catalog, hold, stamps)
            }
            // Put back as it was left: nothing is read, nothing is brought.
            LoadKind::Zone { zone, .. } if self.zones.is_whole(*zone) => Ok(ReadLoad {
                prepared: prepare_with(catalog, hold, &SceneRecord::default())?,
                left_out: Vec::new(),
                zones: ReadZones::None,
            }),
            LoadKind::Zone {
                zone,
                level,
                levels,
            } => {
                let Kept {
                    sheet,
                    met,
                    directory,
                    away,
                    without: lacking,
                } = self.zones.kept(*zone);
                *without = lacking;
                let file = levels.level(*level).map_err(unread);
                let file = file.and_then(|file| scene_file(&file));
                let file =
                    file.map_err(|failure| LoadFailure::of_missing(*level, failure.message))?;
                let opening = ZoneOpening {
                    zone: *zone,
                    level: *level,
                    file: &file,
                    sheet: sheet.as_deref(),
                    had: &met,
                    directory: &directory,
                    away: &away,
                    levels: &**levels,
                    without,
                };
                let (prepared, left_out) = prepare_zone_with(catalog, hold, opening, stamps)?;
                Ok(ReadLoad {
                    prepared,
                    left_out,
                    zones: ReadZones::Opening {
                        file: Arc::new(file),
                        sheet,
                    },
                })
            }
        }
    }
}

impl SceneLoading for SceneLoadHub {
    fn prepare_leased(&self, mut request: SceneLoadRequest) -> (PreparedLoad, Option<Lease>) {
        let again = request.clone();
        let ticket = request.ticket;
        let read_at = self.revisions.generation();
        let mut load = PreparedLoad {
            ticket,
            replaces: matches!(request.kind, LoadKind::Replace(_) | LoadKind::Game { .. }),
            outcome: Err(LoadFailure::new("the load was withdrawn").into()),
            read_at,
            without: Vec::new(),
            refile: None,
        };
        // Withdrawn already: nothing is read for it, its stamps are of no use.
        if !self.is_pending(ticket) {
            return (load, None);
        }
        load.refile = Some(Refile {
            requests: self.requests.clone(),
            request: again,
        });
        let Some(target) = self.target() else {
            let failure = LoadFailure::new("no world was published to load into");
            load.outcome = Err(failure.into());
            return (load, None);
        };
        let hold = request.hold.take();
        let hold = hold.unwrap_or_else(|| target.reserver.hold());
        // A fetch or a decoder that panics fails this load alone: its outcome
        // is filed, so the loads filed after it are not held back for it.
        let without = &mut load.without;
        let outcome = caught(|| self.prepare(&request, &target.catalog, hold, without));
        load.outcome = outcome.unwrap_or_else(|why| {
            let failure = LoadFailure::new(format!("preparing the load panicked: {why}"));
            Err(failure.into())
        });
        // A change of the world's components, or of the stamps its imprints
        // stand on, before the boundary turns it down: it is prepared again.
        let prepared_against = target.catalog.generation();
        let generation = Arc::clone(&target.generation);
        let revisions = Arc::clone(&self.revisions);
        let lease = Lease::new(move || {
            generation.load(Ordering::Acquire) == prepared_against
                && revisions.generation() == read_at
        });
        (load, Some(lease))
    }
}

/// Returns the scene file `source` holds, its bytes fetched when not at hand.
fn read(source: &SceneSource) -> Result<SceneFile, LoadFailure> {
    match source {
        SceneSource::Bytes(bytes) => scene_file(bytes),
        SceneSource::Fetch(fetch) => scene_file(&fetch.fetch().map_err(unread)?),
    }
}

fn unread(error: String) -> LoadFailure {
    LoadFailure::new(format!("the scene file could not be read: {error}"))
}

/// Returns the scene file `bytes` hold.
fn scene_file(bytes: &[u8]) -> Result<SceneFile, LoadFailure> {
    SceneFile::from_bytes(bytes)
        .map_err(|error| LoadFailure::new(format!("the bytes hold no scene file: {error:?}")))
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use khora_core::asset::AssetUUID;
    use khora_core::scene::SerializationGoal;
    use khora_data::ecs::World;
    use khora_data::scene::loading::{LoadTicket, SceneFetch};
    use khora_data::scene::{NoLevels, NoStamps};

    use super::*;

    /// A level read while the player changes their mind: the load asked for is withdrawn.
    struct Withdrawing {
        hub: Arc<SceneLoadHub>,
        ticket: OnceLock<LoadTicket>,
        level: SceneFile,
    }

    impl SceneFetch for Withdrawing {
        fn fetch(&self) -> Result<Vec<u8>, String> {
            self.hub.cancel(*self.ticket.get().expect("it is filed"));
            Ok(self.level.to_bytes())
        }
    }

    /// **A game withdrawn as it is read leaves nothing**: prepared, it does not land.
    #[test]
    fn a_game_withdrawn_as_it_is_read_lands_nothing() {
        let hub = Arc::new(SceneLoadHub::new(Arc::default()));
        let mut world = World::new();
        let (id, goal) = (AssetUUID::new(), SerializationGoal::SmallestFileSize);
        let service = SerializationService::new();
        let level = service.save_world(&world, goal).expect("the level saves");
        let save = hub.save_game(&mut world, Some((id, &level)), goal, &NoLevels, &NoStamps);
        let (save, _) = save.expect("the game saves");
        let fetch = Arc::new(Withdrawing {
            hub: Arc::clone(&hub),
            ticket: OnceLock::new(),
            level,
        });
        let kind = LoadKind::Game {
            save: SceneSource::Bytes(save.to_bytes().into()),
            level: Some((id, SceneSource::Fetch(Arc::clone(&fetch) as _))),
            levels: Arc::new(NoLevels),
            without: Vec::new(),
        };
        let ticket = hub.file(&mut world, kind, Arc::new(NoStamps));
        fetch.ticket.set(ticket).expect("filed once");

        for request in hub.requests.drain() {
            let (prepared, _) = hub.prepare_leased(request);
            assert!(prepared.outcome.is_ok(), "{prepared:?}");
            assert!(hub.in_turn(vec![prepared], None).is_empty());
        }

        assert!(hub.take_outcome(ticket).is_none());
    }
}
