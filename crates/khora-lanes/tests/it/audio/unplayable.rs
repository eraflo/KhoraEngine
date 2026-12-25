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

//! What the mixing lane does at the edges of what can be played: the end of a
//! one-shot, a source nothing can hear, a sound or a stream with no rate.

use khora_core::audio::StreamInfo;
use khora_core::lane::erased::RunOutcome;
use khora_core::lane::LaneError;
use khora_core::math::Vec3;

use super::fixtures::*;

/// The four frames of a sound starting loud, at half the stream's rate: every
/// second mixed sample falls between two of them.
const LOUD_START: [f32; 4] = [1.0, 0.0, 0.0, 0.5];

/// **A one-shot fades out of its last frame; only a loop goes on to the first.**
///
/// Half a frame past the last one, a one-shot is halfway to silence. The loop
/// is halfway to its start, which it plays next.
#[test]
fn a_one_shot_does_not_blend_its_start_into_its_end() {
    let voice = Voice::playing(&sound(LOUD_START.to_vec(), RATE / 2), 1.0);

    let once = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
    once.recorded();
    assert_eq!(once.block[6..9], [0.5, 0.25, 0.0], "the one-shot's end");

    let looped = Mixer::mono().mix(ALL_VOICES, view_of(None, &[voice.looping()]));
    looped.recorded();
    assert_eq!(looped.block[6..9], [0.5, 0.75, 1.0], "the loop's seam");
}

/// **A source nothing can hear stays where it is.**
///
/// At no finite place or volume it is not mixed; it is not advanced either,
/// so it goes on from there once it is set right. One that never started has
/// no state.
#[test]
fn a_source_nothing_can_hear_stays_where_it_is() {
    let tone = constant(0.01, 8192);
    let mut started = Voice::playing(&tone, 1.0);
    started.state = Some(started.state_at(100.0));
    let fresh = Voice::playing(&tone, 1.0);

    for looping in [false, true] {
        for (volume, x) in [(f32::NAN, 0.0), (f32::INFINITY, 0.0), (1.0, f32::NAN)] {
            for voice in [&started, &fresh] {
                let mut voice = voice.clone();
                voice.looping = looping;
                let mut view = view_of(Some(Vec3::ZERO), std::slice::from_ref(&voice));
                view.sources[0].volume = volume;
                view.sources[0].position = Vec3::new(x, 0.0, 0.0);

                let mixed = Mixer::stereo().mix(ALL_VOICES, view);

                assert_eq!(
                    mixed.state_of(0),
                    voice.state,
                    "volume {volume}, at {x}, looping: {looping}"
                );
                assert!(mixed.block.iter().all(|sample| *sample == 0.0));
            }
        }
    }
}

/// **A sound with no rate plays nothing and holds its source in place.**
///
/// Beside it, an ordinary source is heard.
#[test]
fn a_sound_with_no_rate_plays_nothing() {
    let rateless = sound(vec![0.5; 64], 0);
    let mut held = Voice::playing(&rateless, 1.0);
    held.state = Some(held.state_at(3.0));
    let looping = Voice::playing(&sound(vec![0.5; 32], 0), 1.0).looping();
    let tone = Voice::playing(&constant(0.01, 8192), 1.0);

    let mixed = Mixer::mono().mix(
        ALL_VOICES,
        view_of(None, &[held.clone(), looping.clone(), tone.clone()]),
    );

    assert_eq!(mixed.state_of_voice(&held), held.state);
    assert_eq!(mixed.state_of_voice(&looping), None);
    assert_eq!(mixed.state_of_voice(&tone), Some(tone.state_at(1024.0)));
    let alone = Mixer::mono().mix(ALL_VOICES, view_of(None, &[tone]));
    assert_same_mix(&mixed.block, &alone.block, "the ordinary source");
}

/// **A stream with no channel or no rate fails the lane, and stops no source.**
///
/// Nothing is pushed to the bus and no playback state is reported, so every
/// source goes on from where it is once the stream is a real one.
#[test]
fn a_stream_with_no_channel_or_no_rate_fails_the_lane() {
    let mut voice = Voice::playing(&constant(0.01, 8192), 1.0).looping();
    voice.state = Some(voice.state_at(100.0));

    for (channels, sample_rate) in [(0, RATE), (2, 0), (0, 0)] {
        let mut mixer = Mixer::on_stream(StreamInfo {
            channels,
            sample_rate,
        });

        let mixed = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

        assert!(
            matches!(
                &mixed.run.outcome,
                RunOutcome::Failed(LaneError::InvalidInput { .. })
            ),
            "{channels} channels at {sample_rate} Hz: {:?}",
            mixed.run.outcome
        );
        assert_eq!(mixed.blocks, 0, "nothing is mixed");
        assert!(mixed.playback.is_none(), "no state is reported");
    }
}
