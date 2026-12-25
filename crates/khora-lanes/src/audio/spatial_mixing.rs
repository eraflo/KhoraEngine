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

//! The audio family's lane: the frame's sources, spatialised and mixed.
//!
//! See the book: concepts/audio.md, "How sound reaches the speakers".

use std::sync::Arc;
use std::time::Duration;

use khora_core::agent::gorna::StrategyId;
use khora_core::asset::AssetUUID;
use khora_core::audio::{AudioMixBus, StreamInfo};
use khora_core::lane::cost::{Cost, PerDevice};
use khora_core::lane::level::{Impact, Level};
use khora_core::lane::LaneError;
use khora_core::lane::{Lane, LaneReport};
use khora_core::math::AffineTransform;
use khora_data::ecs::PlaybackState;
use khora_data::flow::{AudioPlaybackUpdate, AudioSourceSnapshot, AudioView};
use khora_macros::LaneInputs;

use super::family::{AudioFamily, AudioOutputs};

/// The frames mixed per record: one display frame at 60 Hz and 48 kHz (about
/// 800), with headroom.
const FRAMES_PER_TICK: usize = 1024;

/// What mixing one voice for one block costs on the host.
const MIXED_VOICE: Duration = Duration::from_micros(4);
/// What advancing one virtual voice costs on the host.
const VIRTUAL_VOICE: Duration = Duration::from_nanos(50);
/// What a block costs before any voice: clearing, limiting, pushing it.
const BLOCK: Duration = Duration::from_micros(2);

/// The levels, cheapest first, and the voices each mixes at most.
const LEVELS: [Level; 3] = [
    voices(StrategyId::LowPower, "8 voices", Impact::Minor),
    voices(StrategyId::Balanced, "32 voices", Impact::Minor),
    voices(StrategyId::HighPerformance, "128 voices", Impact::None),
];
const VOICE_CAPS: [usize; 3] = [8, 32, 128];

/// Builds a level of the lane, which holds no memory: it differs by the voices it mixes.
const fn voices(id: StrategyId, name: &'static str, impact: Impact) -> Level {
    Level {
        id,
        name,
        impact,
        memory: PerDevice {
            cpu: 0,
            gpu: 0,
            npu: 0,
            other: 0,
        },
    }
}

/// A lane that spatialises the frame's playing sources and mixes them into the mix bus.
///
/// A level mixes at most 8, 32 or 128 voices, the most audible first: the highest
/// priority, then the loudest at the listener. The others are virtual: their playback
/// advances as a mixed voice's would, so one that becomes audible resumes in place.
/// Every source's state lands, in View order, in the family's
/// [`AudioPlaybackWriteback`](khora_data::flow::AudioPlaybackWriteback).
#[derive(Default)]
pub struct SpatialMixingLane {
    /// The block mixed this frame, kept so a steady frame allocates nothing.
    block: Vec<f32>,
    /// The sources that play this frame, by index in the View, with their
    /// rank key; kept for the same reason.
    playing: Vec<(usize, Rank)>,
    /// Whether each source of the View is mixed this frame.
    mixed: Vec<bool>,
}

impl Lane for SpatialMixingLane {
    type Family = AudioFamily;
    type Inputs<'f> = SpatialMixingInputs<'f>;

    fn levels(&self) -> &[Level] {
        &LEVELS
    }

    /// Every playing source costs a mixed voice up to the level's cap, and a
    /// virtual one beyond it — all on the host.
    fn cost(&self, level: usize, inputs: &SpatialMixingInputs<'_>) -> Cost {
        let playing = inputs
            .view
            .sources
            .iter()
            .filter(|source| plays(source))
            .count();
        let cap = VOICE_CAPS.get(level).copied().unwrap_or(0);
        let mixed = playing.min(cap) as u32;
        let virtual_voices = playing.saturating_sub(cap) as u32;
        Cost {
            time: PerDevice {
                cpu: BLOCK + MIXED_VOICE * mixed + VIRTUAL_VOICE * virtual_voices,
                ..PerDevice::default()
            },
            ..Cost::default()
        }
    }

    fn record(
        &mut self,
        level: usize,
        inputs: &mut SpatialMixingInputs<'_>,
        out: &mut AudioOutputs,
    ) -> Result<LaneReport, LaneError> {
        let cap = VOICE_CAPS
            .get(level)
            .copied()
            .ok_or(LaneError::InvalidInput {
                expected: "a voice level the lane offers",
                received: format!("level {level}"),
            })?;
        let view = inputs.view;
        let stream = inputs.mix_bus.stream_info();
        if !stream.is_playable() {
            return Err(LaneError::InvalidInput {
                expected: "a stream with a channel and a sample rate",
                received: format!("{stream:?}"),
            });
        }
        let channels = stream.channels as usize;
        self.block.clear();
        self.block.resize(FRAMES_PER_TICK * channels, 0.0);

        self.choose_voices(view, cap);
        let updates = &mut out.playback.updates;
        updates.reserve(view.sources.len());
        for (index, source) in view.sources.iter().enumerate() {
            let new_state = if self.mixed[index] {
                mix_voice(source, view.listener_transform, &stream, &mut self.block)
            } else {
                advance_voice(source, &stream)
            };
            updates.push(AudioPlaybackUpdate {
                entity: source.entity,
                new_state,
            });
        }

        // Limiter. A sample no source made finite is silence, never a NaN
        // that would silence every other source downstream.
        for sample in &mut self.block {
            *sample = if sample.is_nan() {
                0.0
            } else {
                sample.clamp(-1.0, 1.0)
            };
        }
        inputs.mix_bus.write_block(&self.block);
        Ok(LaneReport {
            done: 1.0,
            stalled: false,
            message: None,
        })
    }
}

impl SpatialMixingLane {
    /// Marks the `cap` most audible playing sources as mixed.
    fn choose_voices(&mut self, view: &AudioView, cap: usize) {
        self.playing.clear();
        self.playing.extend(
            view.sources
                .iter()
                .enumerate()
                .filter(|(_, source)| plays(source))
                .map(|(index, source)| (index, rank(source, view.listener_transform))),
        );
        // The highest priority, then the loudest; a tie keeps View order.
        self.playing.sort_by(|(a_index, a), (b_index, b)| {
            b.priority
                .cmp(&a.priority)
                .then(b.gain.total_cmp(&a.gain))
                .then(a_index.cmp(b_index))
        });
        self.mixed.clear();
        self.mixed.resize(view.sources.len(), false);
        for &(index, _) in self.playing.iter().take(cap) {
            self.mixed[index] = true;
        }
    }
}

/// What a lane mixes the most audible sources by: priority first, then the
/// gain at the listener.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rank {
    priority: u8,
    gain: f32,
}

/// What the mixing lane reads each frame: the sources the `AudioFlow`
/// projected, and the bus the backend's callback drains.
#[derive(LaneInputs)]
pub struct SpatialMixingInputs<'f> {
    /// The listener and every source, snapshotted for this frame.
    #[bus]
    pub view: &'f AudioView,
    /// The bus the mixed block is pushed into.
    #[resource]
    pub mix_bus: &'f Arc<dyn AudioMixBus>,
}

/// Returns whether `source` is heard this frame.
///
/// It can be heard, is started or plays by itself, and has frames left.
fn plays(source: &AudioSourceSnapshot) -> bool {
    let frames = frames_of(source);
    let before_its_end = starting_state(source)
        .is_some_and(|state| source.looping || (!state.ended && state.cursor < frames as f64));
    before_its_end && can_be_heard(source)
}

/// Returns whether `source` has a sound to play, and a finite place and volume to play it at.
fn can_be_heard(source: &AudioSourceSnapshot) -> bool {
    let placed = [source.position.x, source.position.y, source.position.z]
        .iter()
        .all(|axis| axis.is_finite());
    frames_of(source) > 0 && placed && source.volume.is_finite()
}

/// Returns the number of frames `source`'s sound can play; zero for an empty
/// one, or one with no sample rate.
fn frames_of(source: &AudioSourceSnapshot) -> usize {
    let sound = &source.handle;
    if sound.sample_rate == 0 {
        return 0;
    }
    sound
        .samples
        .len()
        .checked_div(sound.channels as usize)
        .unwrap_or(0)
}

/// Returns the state `source` starts the frame in: its own, or the start of its
/// sound when it plays by itself.
///
/// A state naming another sound than the source's, or at no finite cursor,
/// counts as none: a sound swapped on a source never resumes where the old one
/// was. An ended state on a source that now loops starts its sound again.
fn starting_state(source: &AudioSourceSnapshot) -> Option<PlaybackState> {
    let sound = source.sound?;
    match &source.state {
        Some(state) if state.sound == sound && state.cursor.is_finite() => {
            if state.ended && source.looping {
                Some(PlaybackState::at(sound, 0.0))
            } else {
                Some(state.clone())
            }
        }
        _ if source.autoplay => Some(PlaybackState::at(sound, 0.0)),
        _ => None,
    }
}

/// Returns what `source` reports while it [cannot be heard](can_be_heard).
///
/// Its sound has not landed yet or has no frame to play, or the source is at
/// no finite place or volume: the state it holds is kept, unchanged, when that
/// is its starting state; otherwise `None`.
fn waiting(source: &AudioSourceSnapshot, starting: &PlaybackState) -> Option<PlaybackState> {
    source.state.clone().filter(|held| held == starting)
}

/// Returns the state of a one-shot whose cursor moved to `cursor`: ended at
/// the sound's end once it reached it.
fn one_shot_at(sound: AssetUUID, cursor: f64, end: f64) -> PlaybackState {
    if cursor >= end {
        PlaybackState::ended(sound, end)
    } else {
        PlaybackState::at(sound, cursor)
    }
}

/// Returns the gain and the pan `source` is heard with at `listener`.
///
/// The gain falls off with the inverse square of the distance; the pan is
/// where it sits across the listener's right. Without a listener: its own
/// volume, centred.
fn gain_and_pan(source: &AudioSourceSnapshot, listener: Option<AffineTransform>) -> (f32, f32) {
    let Some(listener) = listener else {
        return (source.volume, 0.5);
    };
    let to_source = source.position - listener.translation();
    let distance = to_source.length();
    let gain = source.volume / (1.0 + distance * distance);
    let pan = if distance > 0.001 {
        (to_source.normalize().dot(listener.right()) + 1.0) * 0.5
    } else {
        0.5
    };
    (gain, pan)
}

/// Returns how audible `source` is: what its voice is ranked by.
fn rank(source: &AudioSourceSnapshot, listener: Option<AffineTransform>) -> Rank {
    Rank {
        priority: source.priority,
        gain: gain_and_pan(source, listener).0,
    }
}

/// Mixes one block of `source` into `block` and returns its state after it:
/// at the sound's end once a one-shot ended, `None` when it does not play.
fn mix_voice(
    source: &AudioSourceSnapshot,
    listener: Option<AffineTransform>,
    stream: &StreamInfo,
    block: &mut [f32],
) -> Option<PlaybackState> {
    let state = starting_state(source)?;
    let sound = &source.handle;
    let frames = frames_of(source);
    let channels = stream.channels as usize;
    if !can_be_heard(source) {
        return waiting(source, &state);
    }
    if state.ended {
        return Some(state);
    }
    let sound_channels = sound.channels as usize;
    let ratio = playback_ratio(source, stream);
    let (gain, pan) = gain_and_pan(source, listener);
    let (left, right) = (gain * (1.0 - pan).sqrt(), gain * pan.sqrt());
    let audible = left.is_finite() && right.is_finite();
    let end = frames as f64;

    let mut cursor = state.cursor;
    for frame in 0..block.len() / channels {
        if cursor >= end {
            if !source.looping {
                // Ended: the state stays, at the sound's end, so the source is
                // not started again.
                return Some(PlaybackState::ended(state.sound, end));
            }
            cursor %= end;
        }
        let at = cursor.floor() as usize;
        let &first = sound.samples.get(at * sound_channels)?;
        // After its last frame, a loop goes on to its first, a one-shot to silence.
        let next = match at + 1 {
            next if next < frames => Some(next),
            _ => source.looping.then_some(0),
        };
        let second = next
            .and_then(|next| sound.samples.get(next * sound_channels).copied())
            .unwrap_or(0.0);
        if audible {
            let sample = first + (second - first) * cursor.fract() as f32;
            let out = frame * channels;
            if channels == 2 {
                block[out] += sample * left;
                block[out + 1] += sample * right;
            } else {
                block[out] += sample * gain;
            }
        }
        cursor += ratio;
    }
    if source.looping {
        return Some(PlaybackState::at(state.sound, cursor));
    }
    // A one-shot that read its last frame in this block ends there.
    Some(one_shot_at(state.sound, cursor, end))
}

/// Returns how many frames of `source`'s sound one frame of the stream plays.
fn playback_ratio(source: &AudioSourceSnapshot, stream: &StreamInfo) -> f64 {
    f64::from(source.handle.sample_rate) / f64::from(stream.sample_rate)
}

/// Advances a virtual voice by one block, as [`mix_voice`] would have, without
/// mixing it: the same end, the same wraps.
fn advance_voice(source: &AudioSourceSnapshot, stream: &StreamInfo) -> Option<PlaybackState> {
    let state = starting_state(source)?;
    let frames = frames_of(source) as f64;
    if !can_be_heard(source) {
        return waiting(source, &state);
    }
    if state.ended {
        return Some(state);
    }
    let ratio = playback_ratio(source, stream);
    let block = FRAMES_PER_TICK as f64;
    let cursor = state.cursor;
    // A mixed voice checks its cursor before each frame it reads: the last
    // check of the block sees `cursor + (block - 1) × ratio`.
    let last_read = cursor + (block - 1.0) * ratio;
    let cursor = if last_read >= frames {
        if !source.looping {
            return Some(PlaybackState::ended(state.sound, frames));
        }
        last_read.rem_euclid(frames) + ratio
    } else if source.looping {
        cursor + block * ratio
    } else {
        return Some(one_shot_at(state.sound, cursor + block * ratio, frames));
    };
    Some(PlaybackState::at(state.sound, cursor))
}
