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

//! Sounds: a sound an audio source plays is replaced in the store when its
//! file changes, and dropped when its file goes.

use std::io::Cursor;

use khora_data::assets::SoundData;
use khora_data::ecs::AudioSource;

use super::*;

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

/// The number of samples of the copy of `sound` the store holds, if any.
fn stored_samples(project: &Project, sound: &AssetUUID) -> Option<usize> {
    project
        .store
        .store::<SoundData>()
        .read()
        .unwrap()
        .get(sound)
        .map(|copy| copy.samples.len())
}

/// **A rewritten sound file is played anew**: the store's copy of the sound a
/// source names is replaced under the same uuid, as a mesh's is.
#[test]
fn a_rewritten_sound_file_replaces_its_stored_copy() {
    let path = "sounds/bell.wav";
    let bell = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, wav_of(64))]);
    let mut world = World::new();
    world.spawn(AudioSource::new(AssetRef::Asset(bell)));
    project.tick(&mut world);
    assert_eq!(stored_samples(&project, &bell), Some(64), "the premise");

    project.write(path, &wav_of(128));
    project.invalidate(&bell);
    project.tick(&mut world);

    assert_eq!(
        stored_samples(&project, &bell),
        Some(128),
        "the source must play the rewritten sound, not the one first decoded"
    );
}

/// **A deleted sound file stops playing**: the store's copy of a sound gone
/// from the index is dropped, as a mesh's is.
#[test]
fn a_deleted_sound_file_drops_its_stored_copy() {
    let path = "sounds/bell.wav";
    let bell = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, wav_of(64))]);
    let mut world = World::new();
    world.spawn(AudioSource::new(AssetRef::Asset(bell)));
    project.tick(&mut world);
    assert_eq!(stored_samples(&project, &bell), Some(64), "the premise");

    project.remove_and_reindex(path);
    project.invalidate(&bell);
    project.tick(&mut world);

    assert_eq!(
        stored_samples(&project, &bell),
        None,
        "a sound whose file is gone must not keep playing"
    );
}
