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

//! A sound goes on from where it was when a sheet was laid, once it is wiped.

use std::sync::{Arc, Mutex};

use khora_agents::lane_agent::{lane_agent, LaneAgent};
use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::audio::{AudioMixBus, StreamInfo};
use khora_core::ecs::entity::EntityId;
use khora_core::gpu::DeviceCaps;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;
use khora_data::assets::SoundData;
use khora_data::ecs::{AssetRef, AudioSource, GlobalTransform, PlaybackState, World};
use khora_data::AssetStore;

use super::{audio_registration, run_audio_frame};

/// A mix bus keeping every block it is given.
#[derive(Default)]
struct RecordingMix(Mutex<Vec<Vec<f32>>>);

impl AudioMixBus for RecordingMix {
    fn stream_info(&self) -> StreamInfo {
        StreamInfo {
            channels: 2,
            sample_rate: 48_000,
        }
    }

    fn write_block(&self, samples: &[f32]) {
        self.0.lock_recovered().push(samples.to_vec());
    }

    fn pull(&self, out: &mut [f32]) {
        out.fill(0.0);
    }
}

/// A world heard frame by frame.
struct Stage {
    world: World,
    mix: Arc<RecordingMix>,
    runtime: Arc<Runtime>,
    agent: LaneAgent,
    store: AssetStore,
    frame: u64,
}

impl Stage {
    fn new() -> Self {
        let mix = Arc::new(RecordingMix::default());
        let store = AssetStore::new();
        let mut runtime = Runtime::new();
        let bus: Arc<dyn AudioMixBus> = Arc::clone(&mix) as _;
        runtime.resources.insert(bus);
        runtime.resources.insert(store.clone());
        Self {
            world: World::new(),
            mix,
            runtime: Arc::new(runtime),
            agent: lane_agent(audio_registration(), &DeviceCaps::default()),
            store,
            frame: 0,
        }
    }

    /// Spawns a source playing a ramp of `frames` samples, no two alike.
    fn play(&mut self, name: &str, frames: usize) -> EntityId {
        let sound = AssetUUID::new_v5(name);
        let ramp = (0..frames).map(|at| 0.5 * (at + 1) as f32 / frames as f32);
        let data = SoundData {
            samples: ramp.collect(),
            channels: 1,
            sample_rate: 48_000,
        };
        let sounds = self.store.store::<SoundData>();
        sounds
            .write_recovered()
            .insert(sound, AssetHandle::new(data));
        self.world.spawn((
            AudioSource::new(AssetRef::Asset(sound)),
            GlobalTransform::identity(),
        ))
    }

    /// Runs `frames` frames, and returns the blocks heard over them.
    fn hear(&mut self, frames: usize) -> Vec<Vec<f32>> {
        for _ in 0..frames {
            self.frame += 1;
            run_audio_frame(&mut self.world, &self.runtime, &mut self.agent, self.frame);
        }
        std::mem::take(&mut *self.mix.0.lock_recovered())
    }

    fn state(&self, source: EntityId) -> Option<PlaybackState> {
        self.world.get::<PlaybackState>(source).cloned()
    }
}

/// **A sound goes on from where the photo was**, sample for sample as it did from there:
/// one that ended since is heard to its end again, one that had ended stays silent, and
/// one started since is heard no more.
#[test]
fn a_sound_goes_on_from_where_the_photo_was() {
    let mut stage = Stage::new();
    let music = stage.play("sounds/music.wav", 48_000);
    let ended = stage.play("sounds/ended.wav", 700);
    stage.hear(3);
    let blip = stage.play("sounds/blip.wav", 3_000);
    stage.hear(1);
    let laid = [music, ended, blip].map(|source| stage.state(source));
    let is_ended = |state: &Option<PlaybackState>| state.as_ref().map(|state| state.ended);
    assert_eq!(
        laid.each_ref().map(is_ended),
        [Some(false), Some(true), Some(false)],
        "premise: two play, one ended"
    );
    stage.world.lay_sheet();

    let before = stage.hear(6);
    assert_eq!(is_ended(&stage.state(blip)), Some(true), "premise");

    for _ in 0..2 {
        stage.play("sounds/since.wav", 9_000);
        stage.world.despawn(music);
        assert_ne!(stage.hear(2), before[..2], "premise: another mix");

        assert!(stage.world.wipe_sheet().is_some());
        let back = [music, ended, blip].map(|source| stage.state(source));
        assert_eq!(back, laid, "each is where it was in its sound");
        assert_eq!(stage.hear(6), before, "the mix goes on as it did");
    }
}
