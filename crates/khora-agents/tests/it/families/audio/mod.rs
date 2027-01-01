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

//! The audio family, run as the engine runs it: the flow projects, the
//! agent mixes, the writeback applies.

mod sounds_after_a_return;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::families::{agent_of, run_once};
use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::audio::{AudioMixBus, StreamInfo};
use khora_core::lane::io::FrameId;
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::math::Vec3;
use khora_core::sync::RwLockExt;
use khora_core::Runtime;
use khora_data::assets::SoundData;
use khora_data::ecs::{
    AssetRef, AudioSource, DataSystemRegistration, GlobalTransform, PlaybackState, SystemContext,
    Tick, World,
};
use khora_data::flow::{AudioFlow, AudioPlaybackWriteback, AudioView, Flow, Selection};
use khora_data::AssetStore;

// ─── Fixtures ───────────────────────────────────────────────────────────────

/// A mix bus counting the blocks it is given.
#[derive(Default)]
pub struct CountingMix {
    blocks: AtomicUsize,
}

impl AudioMixBus for CountingMix {
    fn stream_info(&self) -> StreamInfo {
        StreamInfo {
            channels: 2,
            sample_rate: 48_000,
        }
    }

    fn write_block(&self, _samples: &[f32]) {
        self.blocks.fetch_add(1, Ordering::SeqCst);
    }

    fn pull(&self, out: &mut [f32]) {
        out.fill(0.0);
    }
}

/// A runtime holding `mix` as the engine registers the mix bus.
pub fn runtime_with(mix: Arc<dyn AudioMixBus>) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.resources.insert(mix);
    runtime
}

/// A steady tone of `frames` frames, as the store holds it.
fn sound(frames: usize) -> AssetHandle<SoundData> {
    AssetHandle::new(SoundData {
        samples: vec![0.01; frames],
        channels: 1,
        sample_rate: 48_000,
    })
}

/// A mix bus counting the stream frames it was given that hold a sound.
#[derive(Default)]
struct ListeningMix {
    heard: AtomicUsize,
}

impl AudioMixBus for ListeningMix {
    fn stream_info(&self) -> StreamInfo {
        StreamInfo {
            channels: 2,
            sample_rate: 48_000,
        }
    }

    fn write_block(&self, samples: &[f32]) {
        let heard = samples
            .chunks(2)
            .filter(|frame| frame.iter().any(|sample| *sample != 0.0))
            .count();
        self.heard.fetch_add(heard, Ordering::SeqCst);
    }

    fn pull(&self, out: &mut [f32]) {
        out.fill(0.0);
    }
}

/// The playback writeback `DataSystem`, as the engine collects it.
fn playback_writeback() -> &'static DataSystemRegistration {
    khora_script::inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == "audio_playback_writeback")
        .expect("the audio playback writeback is registered")
}

/// Runs one frame of `world` as the engine does: the flow projects, the
/// family mixes, the writeback applies.
fn run_audio_frame(
    world: &mut World,
    runtime: &Arc<Runtime>,
    agent: &mut khora_agents::lane_agent::LaneAgent,
    frame: u64,
) {
    let mut bus = LaneBus::new();
    bus.set_frame(FrameId(frame));
    bus.publish(AudioFlow.project(world, &Selection::new(), runtime));
    let mut deck = OutputDeck::new();
    run_once(agent, runtime, &bus, &mut deck);
    world.begin_run();
    (playback_writeback().run)(
        world,
        runtime,
        &mut deck,
        SystemContext {
            since: Tick(0),
            resumed: false,
            scope: None,
        },
    );
    world.end_run();
}

/// The view the `AudioFlow` projects from `count` sources playing one tone
/// the runtime's asset store holds.
fn view_of_sources(count: usize) -> AudioView {
    let tone = AssetUUID::new_v5("sounds/tone.wav");
    let store = AssetStore::new();
    store
        .store::<SoundData>()
        .write_recovered()
        .insert(tone, sound(4096));
    let mut world = World::new();
    for k in 0..count {
        world.spawn((
            AudioSource::new(AssetRef::Asset(tone)),
            GlobalTransform::at_position(Vec3::new(k as f32, 0.0, 0.0)),
        ));
    }
    let mut runtime = Runtime::new();
    runtime.resources.insert(store);
    AudioFlow.project(&world, &Selection::new(), &runtime)
}

// ─── The agent ──────────────────────────────────────────────────────────────

/// **A frame through the agent**, as the scheduler runs it: the agent mixes
/// the frame's sources into one block on the mix bus and commits one playback
/// update per source into the deck.
#[test]
fn the_audio_agent_mixes_a_frame_into_its_playback_slot() {
    let mix = Arc::new(CountingMix::default());
    let runtime = Arc::new(runtime_with(mix.clone()));
    let mut agent = agent_of("audio");
    let mut bus = LaneBus::new();
    bus.set_frame(FrameId(1));
    bus.publish(view_of_sources(3));
    let mut deck = OutputDeck::new();

    run_once(&mut agent, &runtime, &bus, &mut deck);

    let playback = deck
        .get::<AudioPlaybackWriteback>()
        .expect("the agent committed the playback slot");
    assert_eq!(playback.updates.len(), 3, "one update per source");
    assert!(
        playback
            .updates
            .iter()
            .all(|update| update.new_state.is_some()),
        "every source is playing"
    );
    assert_eq!(mix.blocks.load(Ordering::SeqCst), 1, "one block was mixed");
}

/// **An autoplay one-shot plays once.** Frame after frame, as the engine runs
/// them (the flow projects, the family mixes, the writeback applies), a
/// non-looping source that starts by itself is heard to its sound's end, and
/// never again over the frames after it.
#[test]
fn an_autoplay_one_shot_plays_once() {
    // A block and a half: the sound ends inside the second frame.
    const SOUND_FRAMES: usize = 1500;
    const FRAMES_RUN: u64 = 8;
    let blip = AssetUUID::new_v5("sounds/blip.wav");
    let store = AssetStore::new();
    store
        .store::<SoundData>()
        .write_recovered()
        .insert(blip, sound(SOUND_FRAMES));
    let mix = Arc::new(ListeningMix::default());
    let mut runtime = runtime_with(mix.clone());
    runtime.resources.insert(store);
    let runtime = Arc::new(runtime);
    let mut world = World::new();
    let source = world.spawn((
        AudioSource::new(AssetRef::Asset(blip)),
        GlobalTransform::identity(),
    ));
    let mut agent = agent_of("audio");

    for frame in 1..=FRAMES_RUN {
        run_audio_frame(&mut world, &runtime, &mut agent, frame);
    }

    assert_eq!(
        mix.heard.load(Ordering::SeqCst),
        SOUND_FRAMES,
        "over {FRAMES_RUN} frames the one-shot is heard once, to its end, and never restarted"
    );
    assert_eq!(
        world.get::<PlaybackState>(source),
        Some(&PlaybackState::ended(blip, SOUND_FRAMES as f64)),
        "the ended one-shot keeps its playback state, ended at its sound's end"
    );
}

/// **A loaded one-shot that ended stays ended while its sound lands.** A game
/// save brings a source's state back at its sound's end before the sound is
/// decoded: over the frames the sound is not in the store yet, and the frames
/// after it lands, the one-shot is never heard again.
#[test]
fn a_loaded_ended_one_shot_stays_ended_while_its_sound_lands() {
    const SOUND_FRAMES: usize = 1500;
    let blip = AssetUUID::new_v5("sounds/blip.wav");
    let store = AssetStore::new();
    let mix = Arc::new(ListeningMix::default());
    let mut runtime = runtime_with(mix.clone());
    runtime.resources.insert(store.clone());
    let runtime = Arc::new(runtime);
    let mut world = World::new();
    let ended = PlaybackState::ended(blip, SOUND_FRAMES as f64);
    let source = world.spawn((
        AudioSource::new(AssetRef::Asset(blip)),
        GlobalTransform::identity(),
        ended.clone(),
    ));
    let mut agent = agent_of("audio");

    // The sound is still decoding.
    run_audio_frame(&mut world, &runtime, &mut agent, 1);
    store
        .store::<SoundData>()
        .write_recovered()
        .insert(blip, sound(SOUND_FRAMES));
    for frame in 2..=8 {
        run_audio_frame(&mut world, &runtime, &mut agent, frame);
    }

    assert_eq!(
        mix.heard.load(Ordering::SeqCst),
        0,
        "a one-shot the save says ended must not play again once its sound lands"
    );
    assert_eq!(
        world.get::<PlaybackState>(source),
        Some(&ended),
        "the loaded state is kept while its sound is not in the store"
    );
}

/// **A reloaded one-shot that ended stays ended.** Its sound replaced in the
/// store under the same uuid by a longer one, as a hot reload of an edited
/// file replaces it, the source is not heard again.
#[test]
fn a_one_shot_that_ended_stays_ended_when_its_sound_is_reloaded_longer() {
    const SOUND_FRAMES: usize = 1500;
    let blip = AssetUUID::new_v5("sounds/blip.wav");
    let store = AssetStore::new();
    store
        .store::<SoundData>()
        .write_recovered()
        .insert(blip, sound(SOUND_FRAMES));
    let mix = Arc::new(ListeningMix::default());
    let mut runtime = runtime_with(mix.clone());
    runtime.resources.insert(store.clone());
    let runtime = Arc::new(runtime);
    let mut world = World::new();
    let source = world.spawn((
        AudioSource::new(AssetRef::Asset(blip)),
        GlobalTransform::identity(),
    ));
    let mut agent = agent_of("audio");
    for frame in 1..=4 {
        run_audio_frame(&mut world, &runtime, &mut agent, frame);
    }

    store
        .store::<SoundData>()
        .write_recovered()
        .insert(blip, sound(2 * SOUND_FRAMES));
    for frame in 5..=8 {
        run_audio_frame(&mut world, &runtime, &mut agent, frame);
    }

    assert_eq!(
        mix.heard.load(Ordering::SeqCst),
        SOUND_FRAMES,
        "the one-shot is heard once, its reload does not start it again"
    );
    assert_eq!(
        world.get::<PlaybackState>(source),
        Some(&PlaybackState::ended(blip, SOUND_FRAMES as f64)),
        "the state still names the reloaded sound, ended where the first copy ended"
    );
}
