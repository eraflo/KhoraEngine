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

//! **A playback update lands on the source it was made for.** The mixing lane
//! writes one update per source of the `AudioView`; the
//! `audio_playback_writeback` `DataSystem` applies each one to that source's
//! `PlaybackState`, whatever else the world holds.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::Vec3;
use khora_core::Runtime;
use khora_data::assets::SoundData;
use khora_data::ecs::{
    AssetRef, AudioSource, DataSystemRegistration, GlobalTransform, PlaybackState, World,
};
use khora_data::flow::{AudioFlow, AudioPlaybackUpdate, AudioPlaybackWriteback, Flow, Selection};

/// The writeback `DataSystem`, as the engine collects it.
fn writeback() -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|registration| registration.name == "audio_playback_writeback")
        .expect("the audio playback writeback is registered")
}

/// The tone's uuid.
fn tone_uuid() -> AssetUUID {
    AssetUUID::new_v5("sounds/tone.wav")
}

/// A reference to a tone.
fn tone() -> AssetRef<SoundData> {
    AssetRef::Asset(tone_uuid())
}

/// Runs the writeback over the updates the mixing lane leaves for one frame:
/// each entity with its new cursor in the tone, `None` for a source that stopped.
fn write_back(world: &mut World, updates: &[(EntityId, Option<f64>)]) {
    let states: Vec<_> = updates
        .iter()
        .map(|&(entity, cursor)| {
            (
                entity,
                cursor.map(|cursor| PlaybackState::at(tone_uuid(), cursor)),
            )
        })
        .collect();
    write_back_states(world, &states);
}

/// Runs the writeback over the states the mixing lane leaves for one frame,
/// `None` for a source that stopped.
fn write_back_states(world: &mut World, updates: &[(EntityId, Option<PlaybackState>)]) {
    let mut deck = OutputDeck::new();
    deck.slot::<AudioPlaybackWriteback>()
        .updates
        .extend(
            updates
                .iter()
                .map(|(entity, new_state)| AudioPlaybackUpdate {
                    entity: *entity,
                    new_state: new_state.clone(),
                }),
        );
    world.begin_run();
    (writeback().run)(
        world,
        &Runtime::new(),
        &mut deck,
        khora_data::ecs::SystemContext {
            since: khora_data::ecs::Tick(0),
            resumed: false,
            scope: None,
        },
    );
    world.end_run();
}

/// The playback state of the one source the audio view carries.
fn projected_state(world: &World) -> Option<PlaybackState> {
    let view = AudioFlow.project(world, &Selection::new(), &Runtime::new());
    assert_eq!(view.sources.len(), 1, "one source in the view");
    view.sources[0].state.clone()
}

/// A source with no place in the world — a level's music, say — is not in the
/// View, so it gets no update; the update of the placed source after it lands
/// on the placed source, not on the music.
#[test]
fn a_playback_update_lands_on_the_source_it_was_made_for() {
    let mut world = World::new();
    let music = world.spawn(AudioSource::new(tone()));
    let placed = world.spawn((
        AudioSource::new(tone()),
        GlobalTransform::at_position(Vec3::new(1.0, 0.0, 0.0)),
    ));
    let view = AudioFlow.project(&world, &Selection::new(), &Runtime::new());
    assert_eq!(
        view.sources.len(),
        1,
        "only the placed source is in the view"
    );

    let mut deck = OutputDeck::new();
    deck.slot::<AudioPlaybackWriteback>()
        .updates
        .push(AudioPlaybackUpdate {
            entity: view.sources[0].entity,
            new_state: Some(PlaybackState::at(tone_uuid(), 777.0)),
        });
    (writeback().run)(
        &mut world,
        &Runtime::new(),
        &mut deck,
        khora_data::ecs::SystemContext {
            since: khora_data::ecs::Tick(0),
            resumed: false,
            scope: None,
        },
    );

    let state_of = |entity| world.get::<PlaybackState>(entity).map(|state| state.cursor);
    assert_eq!(
        state_of(placed),
        Some(777.0),
        "the placed source took its own update"
    );
    assert_eq!(state_of(music), None, "the music was given no update");
}

/// **A source that stops keeps no playback state**, and one started again
/// plays from where the lane starts it, not from where it stopped.
#[test]
fn a_stopped_source_keeps_no_playback_state() {
    let mut world = World::new();
    let source = world.spawn((AudioSource::new(tone()), GlobalTransform::identity()));

    write_back(&mut world, &[(source, Some(10.0))]);
    write_back(&mut world, &[(source, Some(20.0))]);
    assert_eq!(
        world.get::<PlaybackState>(source).map(|state| state.cursor),
        Some(20.0),
        "the playing source took its moving cursor"
    );

    write_back(&mut world, &[(source, None)]);
    assert!(
        world.get::<PlaybackState>(source).is_none(),
        "the stopped source keeps no state"
    );
    assert_eq!(projected_state(&world), None, "the view carries none");

    write_back(&mut world, &[(source, Some(1.0))]);
    assert_eq!(
        projected_state(&world).map(|state| state.cursor),
        Some(1.0),
        "started again, it plays from its new cursor"
    );
}

/// **An ended source keeps its playback state.** The lane reports a
/// non-looping source whose sound ended at that sound's end, frame after
/// frame; the writeback keeps that state on the entity, so the source is not
/// started again.
#[test]
fn an_ended_source_keeps_its_playback_state() {
    // The tone's length in frames, where the lane reports it ended.
    const END: f64 = 1500.0;
    let ended = PlaybackState::ended(tone_uuid(), END);
    let mut world = World::new();
    let source = world.spawn((AudioSource::new(tone()), GlobalTransform::identity()));
    write_back(&mut world, &[(source, Some(1024.0))]);

    for frame in 0..3 {
        write_back_states(&mut world, &[(source, Some(ended.clone()))]);
        assert_eq!(
            world.get::<PlaybackState>(source),
            Some(&ended),
            "frame {frame} after the end: the ended source keeps its state at its sound's end"
        );
    }
    assert_eq!(
        projected_state(&world),
        Some(ended),
        "the view carries the ended state, so the lane does not start it again"
    );
}

/// **The audio view follows a moving cursor**: a frame whose only write is
/// a source's new cursor changes the flow's cache key, so the lane never
/// mixes from a cursor it already played.
#[test]
fn a_moving_cursor_invalidates_the_audio_cache() {
    let mut world = World::new();
    let runtime = Runtime::new();
    let source = world.spawn((AudioSource::new(tone()), GlobalTransform::identity()));
    write_back(&mut world, &[(source, Some(10.0))]);
    let before = AudioFlow.cache_key(&world, &runtime);

    write_back(&mut world, &[(source, Some(20.0))]);

    assert_ne!(
        AudioFlow.cache_key(&world, &runtime),
        before,
        "the cursor moved: the cached view, at the old cursor, must not be served"
    );
    assert_eq!(
        projected_state(&world).map(|state| state.cursor),
        Some(20.0)
    );
}

/// **A source removed while it plays leaves no cursor behind**: given back
/// to its entity later, a source that does not play by itself stays silent,
/// and plays nothing from where the removed one was.
#[test]
fn a_source_added_back_does_not_resume_a_stale_cursor() {
    let mut world = World::new();
    let entity = world.spawn((AudioSource::new(tone()), GlobalTransform::identity()));
    write_back(&mut world, &[(entity, Some(500.0))]);

    let _ = world.remove_component::<AudioSource>(entity);
    // The source is out of the view, so the lane reports nothing for it.
    write_back(&mut world, &[]);
    world
        .add_component(
            entity,
            AudioSource {
                autoplay: false,
                ..AudioSource::new(tone())
            },
        )
        .expect("the source is given back");

    assert_eq!(
        projected_state(&world),
        None,
        "a source given back that does not play by itself starts with no cursor"
    );
}
