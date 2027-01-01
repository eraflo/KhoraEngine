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

use khora_core::ecs::ReservationHold;
use khora_core::lane::Lease;
use khora_core::scene::SceneFile;
use khora_core::sync::LockExt;
use khora_data::scene::loading::{
    LoadKind, PreparedLoad, Refile, SceneLoadRequest, SceneLoading, SceneSource,
};
use khora_data::scene::record::ReportEntry;
use khora_data::scene::{
    prepare_with, prepare_zone_with, GameToOpen, GameZones, LoadCatalog, LoadFailure, Prepared,
    SceneRecord, StampSource, ZoneOpening,
};

use super::SceneLoadHub;
use crate::serialization::{SerializationService, SerializationServiceError};
use crate::zones::Kept;

impl SceneLoadHub {
    /// Prepares the saved game `game`, its sections read: whatever is wrong with it is told here.
    pub(super) fn prepare_game(
        &self,
        game: GameToOpen<'_>,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        stamps: &dyn StampSource,
    ) -> Result<(Prepared, Vec<ReportEntry>, GameZones), SerializationServiceError> {
        let prepared = SerializationService::prepare_save(game, catalog, hold, stamps);
        let (prepared, left_out, mut zones) = prepared?;
        let sections = self.zones.sections().read(zones.sections);
        zones.sections = sections.map_err(SerializationServiceError::SectionUnread)?;
        Ok((prepared, left_out, zones))
    }

    /// Reads and prepares what `request` loads against `catalog`, its ids held by `hold`.
    fn prepare(
        &self,
        request: &SceneLoadRequest,
        catalog: &LoadCatalog,
        hold: ReservationHold,
    ) -> Result<(Prepared, Vec<ReportEntry>), SerializationServiceError> {
        let stamps = &*request.stamps;
        match &request.kind {
            LoadKind::Add(source) | LoadKind::Replace(source) => {
                let file = Arc::new(read(source)?);
                SerializationService::prepare_file_with(file, catalog, hold, stamps)
            }
            LoadKind::Game {
                save,
                level,
                levels,
                without,
            } => {
                let save = read(save)?;
                let level = level.as_ref();
                let level = level.map(|(id, file)| Ok((*id, read(file)?))).transpose()?;
                let game = GameToOpen {
                    save: &save,
                    level: level.as_ref().map(|(id, file)| (*id, file)),
                    levels: &**levels,
                    without,
                };
                let prepared = self.prepare_game(game, catalog, hold, stamps);
                let (prepared, left_out, zones) = prepared?;
                self.zones.note_game(request.ticket, zones);
                Ok((prepared, left_out))
            }
            LoadKind::Zone { zone, .. } if self.zones.is_whole(*zone) => {
                // Put back as it was left: nothing is read, nothing is brought.
                let nothing = prepare_with(catalog, hold, SceneRecord::default());
                let nothing = nothing.map_err(SerializationServiceError::LoadFailed)?;
                Ok((nothing, Vec::new()))
            }
            LoadKind::Zone {
                zone,
                level,
                levels,
            } => {
                // First: what it is prepared without is noted, whatever refuses it.
                let Kept {
                    sheet,
                    met,
                    directory,
                    away,
                    without,
                } = self.zones.kept(*zone);
                let file = levels.level(*level);
                let file = file.map_err(unread).and_then(|file| scene_file(&file));
                let file = file.map_err(|error| match error {
                    SerializationServiceError::LoadFailed(failure) => {
                        let missing = LoadFailure::of_missing(*level, failure.message);
                        SerializationServiceError::LoadFailed(missing)
                    }
                    error => error,
                });
                let file = Arc::new(file?);
                let opening = ZoneOpening {
                    zone: *zone,
                    level: *level,
                    file: &file,
                    sheet: sheet.as_deref(),
                    had: &met,
                    directory: &directory,
                    away: &away,
                    levels: &**levels,
                    without: &without,
                };
                let prepared = prepare_zone_with(catalog, hold, opening, stamps);
                let prepared = prepared.map_err(SerializationServiceError::LoadFailed)?;
                let brought = prepared.0.away().to_vec();
                self.zones.note_read(request.ticket, file, sheet, brought);
                Ok(prepared)
            }
        }
    }
}

impl SceneLoading for SceneLoadHub {
    fn prepare_leased(&self, mut request: SceneLoadRequest) -> (PreparedLoad, Option<Lease>) {
        let again = request.clone();
        let ticket = request.ticket;
        let replaces = matches!(request.kind, LoadKind::Replace(_) | LoadKind::Game { .. });
        let refile = Some(Refile {
            requests: self.requests.clone(),
            request: again,
        });
        // Withdrawn already: nothing is read for it, its stamps are of no use.
        if self.tickets.lock_recovered().cancelled.contains(&ticket) {
            let prepared = PreparedLoad {
                ticket,
                replaces,
                outcome: Err("the load was withdrawn".to_owned()),
                refile: None,
            };
            return (prepared, None);
        }
        let Some(target) = self.target() else {
            let prepared = PreparedLoad {
                ticket,
                replaces,
                outcome: Err("no world was published to load into".to_owned()),
                refile,
            };
            return (prepared, None);
        };
        let hold = request
            .hold
            .take()
            .unwrap_or_else(|| target.reserver.hold());
        let read_at = self.revisions.generation();
        // A fetch or a decoder that panics fails this load alone: its outcome
        // is filed, so the loads filed after it are not held back for it.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (load, left_out) = self.prepare(&request, &target.catalog, hold)?;
            // Turned down at the boundary, it is prepared again from its request.
            Ok((load.without_source(), left_out))
        }))
        .unwrap_or_else(|panic| {
            let why = panic
                .downcast_ref::<&str>()
                .map(|why| (*why).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            Err(SerializationServiceError::LoadFailed(LoadFailure::new(
                format!("preparing the load panicked: {why}"),
            )))
        })
        .inspect_err(|error| log::warn!("scene load {}: {error}", ticket.0));
        let mut refusal = None;
        let outcome = outcome.map_err(|error| {
            let message = error.to_string();
            refusal = Some(error);
            message
        });
        let mut tickets = self.tickets.lock_recovered();
        let is_awaited = tickets.pending.contains(&ticket);
        if is_awaited {
            tickets.read_at.insert(ticket, read_at);
            tickets.refused.extend(refusal.map(|error| (ticket, error)));
        }
        drop(tickets);
        if !is_awaited {
            // Withdrawn meanwhile: what it noted since is nobody's.
            self.zones.end(ticket);
        }
        // A change of the world's components, or of the stamps its imprints
        // stand on, before the boundary turns it down: it is prepared again.
        let prepared_against = target.catalog.generation();
        let generation = Arc::clone(&target.generation);
        let revisions = Arc::clone(&self.revisions);
        let lease = Lease::new(move || {
            generation.load(Ordering::Acquire) == prepared_against
                && revisions.generation() == read_at
        });
        let prepared = PreparedLoad {
            ticket,
            replaces,
            outcome,
            refile,
        };
        (prepared, Some(lease))
    }
}

/// Returns the scene file `source` holds, its bytes fetched when not at hand.
fn read(source: &SceneSource) -> Result<SceneFile, SerializationServiceError> {
    match source {
        SceneSource::Bytes(bytes) => scene_file(bytes),
        SceneSource::Fetch(fetch) => scene_file(&fetch.fetch().map_err(unread)?),
    }
}

fn unread(error: String) -> SerializationServiceError {
    SerializationServiceError::LoadFailed(LoadFailure::new(format!(
        "the scene file could not be read: {error}"
    )))
}

/// Returns the scene file `bytes` hold.
fn scene_file(bytes: &[u8]) -> Result<SceneFile, SerializationServiceError> {
    SceneFile::from_bytes(bytes).map_err(|error| {
        SerializationServiceError::LoadFailed(LoadFailure::new(format!(
            "the bytes hold no scene file: {error:?}"
        )))
    })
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

    /// **A game withdrawn as it is read leaves nothing**: its zones wait for no landing.
    #[test]
    fn a_game_withdrawn_as_it_is_read_leaves_no_zones() {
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
        }

        assert!(hub.zones().take_game(ticket).is_none());
    }
}
