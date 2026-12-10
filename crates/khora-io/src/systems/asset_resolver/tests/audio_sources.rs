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

//! Audio sources: the sound a source names is saved with it, asked for like
//! any reference once loaded, and carried by the audio view once it landed.

use std::io::Cursor;

use khora_core::asset::kinds;
use khora_core::lane::OutputDeck;
use khora_data::assets::SoundData;
use khora_data::ecs::{
    AudioSource, DataSystemRegistration, GlobalTransform, PlaybackState, SystemContext,
};
use khora_data::flow::{AudioFlow, AudioPlaybackUpdate, AudioPlaybackWriteback, Flow, Selection};
use khora_data::scene::{apply, capture_world, Identity};

use super::watched_references::Project;
use super::*;
use crate::asset::decoders::audio::SymphoniaDecoder;

/// A 16-bit mono WAV of `samples` samples, written in memory.
fn wav_of(samples: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(Cursor::new(&mut bytes), spec).expect("a WAV writer");
    for i in 0..samples {
        writer
            .write_sample((i % 100) as i16 * 100)
            .expect("a sample is written");
    }
    writer.finalize().expect("the WAV is finished");
    bytes
}

/// A project of `files` whose service also decodes sounds, as the
/// application's default decoders do.
fn project_with_sounds(files: &[(&str, Vec<u8>)]) -> Project {
    let project = Project::new(files);
    project
        .service
        .lock()
        .expect("the service's lock")
        .register_decoder::<SoundData>(kinds::SOUND.name(), SymphoniaDecoder);
    project
}

/// Runs frames until nothing more is filed, each followed by the `loading` family's run.
fn settle(project: &Project, world: &mut World) {
    crate::systems::asset_intake::tests::settle(&project.runtime, world, |world| {
        project.frame(world);
    });
}

/// The uuid of the sound `source` names.
fn sound_of(world: &World, source: EntityId) -> AssetUUID {
    world
        .get::<AudioSource>(source)
        .and_then(|playing| playing.sound.as_ref().map(AssetRef::uuid))
        .expect("the source names a sound")
}

/// Hands the audio playback writeback the state the mixing lane leaves a
/// playing `source` in, and runs it, as every frame a source plays does.
fn play_one_block(project: &Project, world: &mut World, source: EntityId) {
    let observer = Observer::DataSystem("audio_playback_writeback");
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: false,
        scope: None,
    };
    let mut deck = OutputDeck::default();
    deck.slot::<AudioPlaybackWriteback>()
        .updates
        .push(AudioPlaybackUpdate {
            entity: source,
            new_state: Some(PlaybackState::at(sound_of(world, source), 1.0)),
        });
    let system = inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == "audio_playback_writeback")
        .expect("the audio playback writeback is registered");
    let tick = world.begin_run();
    (system.run)(world, &project.runtime, &mut deck, ctx);
    world.note_observer_run(observer, tick);
    world.end_run();
}

/// Hands the audio playback writeback `state` for `source`, as the mixing
/// lane leaves it after a block, `None` once it stopped, and runs it.
fn hand_back(project: &Project, world: &mut World, source: EntityId, state: Option<f64>) {
    let observer = Observer::DataSystem("audio_playback_writeback");
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: false,
        scope: None,
    };
    let mut deck = OutputDeck::default();
    deck.slot::<AudioPlaybackWriteback>()
        .updates
        .push(AudioPlaybackUpdate {
            entity: source,
            new_state: state.map(|cursor| PlaybackState::at(sound_of(world, source), cursor)),
        });
    let system = inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == "audio_playback_writeback")
        .expect("the audio playback writeback is registered");
    let tick = world.begin_run();
    (system.run)(world, &project.runtime, &mut deck, ctx);
    world.note_observer_run(observer, tick);
    world.end_run();
}

/// **An audio source plays its saved sound**: a scene saved with a source
/// naming a sound is loaded; the sound is asked for and lands, and the audio
/// view's snapshot of the source carries the store's copy.
#[test]
fn an_audio_source_plays_its_saved_sound() {
    let path = "sounds/bell.wav";
    let bell = AssetUUID::new_v5(path);
    let project = project_with_sounds(&[(path, wav_of(64))]);

    let mut authored = World::new();
    let source = authored.spawn(AudioSource::new(AssetRef::Asset(bell)));
    authored.mark_authored(source).expect("authored");
    let id = authored.persistent_id(source).expect("an id");
    let record = capture_world(&authored).expect("the scene is saved");

    let mut world = World::new();
    apply(&mut world, &record, Identity::Keep).expect("the scene loads");
    let loaded = world.entity_with_id(id).expect("the source is loaded");
    world
        .add_component(loaded, GlobalTransform::identity())
        .expect("the source is placed");

    settle(&project, &mut world);

    let stored = project
        .stored::<SoundData>(&bell)
        .expect("the saved sound lands in the store");
    assert_eq!(stored.samples.len(), 64, "the bell's samples");
    let view = AudioFlow.project(&world, &Selection::new(), &project.runtime);
    assert_eq!(view.sources.len(), 1, "the loaded source is in the view");
    assert_eq!(
        view.sources[0].handle, stored,
        "the snapshot carries the store's copy of the sound"
    );
}

/// **A playing source asks for nothing**: once its sound landed, the frames
/// it plays read no reference row and ask for nothing, as any quiet frame.
/// Its playback position moves every frame, its sound does not.
#[test]
fn a_playing_source_asks_for_nothing() {
    let path = "sounds/bell.wav";
    let bell = AssetUUID::new_v5(path);
    let project = project_with_sounds(&[(path, wav_of(64))]);
    let mut world = World::new();
    let source = world.spawn((
        GlobalTransform::identity(),
        AudioSource::new(AssetRef::Asset(bell)),
    ));
    settle(&project, &mut world);
    assert!(
        project.stored::<SoundData>(&bell).is_some(),
        "the premise: the sound landed"
    );

    for frame in 0..10 {
        play_one_block(&project, &mut world, source);
        assert_eq!(
            project.frame(&mut world),
            Resolved::default(),
            "frame {frame}: the source's sound did not change, no row is read"
        );
    }
}

/// **A source started, stopped and started again asks for nothing**: its
/// cursor moves, its playback state comes and goes, its sound stays.
#[test]
fn a_source_started_stopped_and_started_again_asks_for_nothing() {
    let path = "sounds/bell.wav";
    let bell = AssetUUID::new_v5(path);
    let project = project_with_sounds(&[(path, wav_of(64))]);
    let mut world = World::new();
    let source = world.spawn((
        GlobalTransform::identity(),
        AudioSource::new(AssetRef::Asset(bell)),
    ));
    settle(&project, &mut world);

    let blocks = [
        Some(1.0),
        Some(2.0),
        Some(3.0),
        None,
        Some(1.0),
        Some(2.0),
        None,
    ];
    for (frame, state) in blocks.into_iter().enumerate() {
        hand_back(&project, &mut world, source, state);
        assert_eq!(
            project.frame(&mut world),
            Resolved::default(),
            "frame {frame} ({state:?}): the source's sound did not change, no row is read"
        );
    }
}
