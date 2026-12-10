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

//! Writes the playback states the `SpatialMixingLane` left in the
//! [`AudioPlaybackWriteback`] deck slot back to each source's [`PlaybackState`].

use crate::ecs::SystemContext;
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::Runtime;

use crate::ecs::{AudioSource, DataSystemRegistration, PlaybackState, TickPhase, World};
use crate::flow::AudioPlaybackWriteback;

fn audio_playback_writeback(
    world: &mut World,
    _runtime: &Runtime,
    deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    // A playback state outlives nothing: its source removed, it goes, so a
    // source added back starts from its own start.
    let orphaned: Vec<EntityId> = world
        .query::<(EntityId, &PlaybackState)>()
        .map(|(entity, _)| entity)
        .filter(|&entity| world.get::<AudioSource>(entity).is_none())
        .collect();
    for entity in orphaned {
        let _ = world.remove_component::<PlaybackState>(entity);
    }

    let drained = deck.take::<AudioPlaybackWriteback>();
    if drained.updates.is_empty() {
        return;
    }

    // Each update names its source: a source the View left out (one with no
    // transform) or one despawned since is simply not updated. The state is
    // its entity's own component, apart from the source: a playing source's
    // authored values are never written. A state unchanged is not written.
    for update in drained.updates {
        if world.get::<AudioSource>(update.entity).is_none() {
            continue;
        }
        let held = world.get::<PlaybackState>(update.entity).cloned();
        match (held, update.new_state) {
            (Some(_), None) => {
                let _ = world.remove_component::<PlaybackState>(update.entity);
            }
            (None, Some(state)) => {
                if let Err(error) = world.add_component(update.entity, state) {
                    log::warn!(
                        "audio_playback_writeback: {:?} keeps no playback state: {error:?}",
                        update.entity
                    );
                }
            }
            (Some(held), Some(state)) if held != state => {
                if let Some(mut playing) = world.get_mut::<PlaybackState>(update.entity) {
                    *playing = state;
                }
            }
            _ => {}
        }
    }
}

inventory::submit! {
    DataSystemRegistration {
        name: "audio_playback_writeback",
        phase: TickPhase::Maintenance,
        run: audio_playback_writeback,
        order_hint: 10, // After physics_world_writeback (default 0).
        runs_after: &[],
        observes: &[],
        role: crate::ecs::Role::Serves(khora_core::audio::AUDIO),
    }
}
