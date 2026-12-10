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

//! What one record of the mixing lane does: the levels it offers, the block it
//! pushes to the mix bus, where a source is heard, the playback it reports,
//! and what it is refused without.

use khora_core::agent::gorna::StrategyId;
use khora_core::asset::AssetUUID;
use khora_core::lane::erased::RunOutcome;
use khora_core::lane::guard::{Reason, SourceKind};
use khora_core::lane::Lane;
use khora_core::math::Vec3;
use khora_data::ecs::PlaybackState;
use khora_lanes::audio::SpatialMixingLane;

use super::fixtures::{
    assert_same_mix, constant, empty, energy, ramp, sine, sound, sound_uuid, view_of, Mixer, Voice,
    ALL_VOICES, EIGHT_VOICES,
};

/// The lane offers three levels, cheapest first, under the ids GORNA knew the
/// audio agent's three tiers by.
#[test]
fn the_lane_offers_three_voice_levels_from_low_power_up() {
    let lane: SpatialMixingLane = Default::default();

    let ids: Vec<StrategyId> = lane.levels().iter().map(|level| level.id).collect();

    assert_eq!(
        ids,
        [
            StrategyId::LowPower,
            StrategyId::Balanced,
            StrategyId::HighPerformance
        ]
    );
}

/// Each record pushes one block to the mix bus, whole frames of the stream's
/// channels.
#[test]
fn each_record_pushes_one_block_to_the_mix_bus() {
    let voices = [Voice::playing(&sine(4096, 48_000), 1.0)];
    let mut mixer = Mixer::stereo();

    for frame in 1..=2 {
        let mixed = mixer.mix(EIGHT_VOICES, view_of(None, &voices));
        mixed.recorded();
        assert_eq!(mixed.blocks, 1, "frame {frame}: one block");
        assert!(
            !mixed.block.is_empty(),
            "frame {frame}: the block holds samples"
        );
        assert_eq!(
            mixed.block.len() % 2,
            0,
            "frame {frame}: whole stereo frames"
        );
    }
}

/// A source to the listener's right is heard in the right channel, and not
/// in the left.
#[test]
fn a_source_to_the_right_plays_in_the_right_channel() {
    let voices = [Voice::playing(&sine(1024, 48_000), 1.0).at(Vec3::new(10.0, 0.0, 0.0))];

    let mixed = Mixer::stereo().mix(EIGHT_VOICES, view_of(Some(Vec3::ZERO), &voices));

    assert_eq!(mixed.recorded().updates.len(), 1);
    let left = energy(&mixed.block, 0, 2);
    let right = energy(&mixed.block, 1, 2);
    assert!(
        right > left * 100.0,
        "the right channel is much stronger (left {left}, right {right})"
    );
    assert!(
        left.abs() < 1e-5,
        "the left channel is silent for a source straight to the right (left {left})"
    );
}

/// Without a listener nothing is panned: both channels carry about the same.
#[test]
fn without_a_listener_both_channels_are_balanced() {
    let voices = [Voice::playing(&sine(1024, 48_000), 1.0).at(Vec3::new(10.0, 0.0, 0.0))];

    let mixed = Mixer::stereo().mix(EIGHT_VOICES, view_of(None, &voices));

    mixed.recorded();
    let left = energy(&mixed.block, 0, 2);
    let right = energy(&mixed.block, 1, 2);
    assert!(left > 0.0, "the source is heard");
    assert!(
        (left - right).abs() < left.max(right) * 0.5,
        "the channels are roughly balanced (left {left}, right {right})"
    );
}

/// A non-looping source whose sound ends in the frame is reported at its
/// sound's end, where it is not heard.
#[test]
fn a_finished_source_reports_the_end_of_its_sound() {
    let voices = [Voice::playing(&constant(0.01, 64), 1.0)];

    let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, &voices));

    assert_eq!(mixed.recorded().updates.len(), 1);
    assert_eq!(
        mixed.state_of(0),
        Some(voices[0].ended_at(64.0)),
        "the source ended: its cursor stands at its sound's end"
    );
}

/// **A sound played to its end stays ended.** A non-looping source that
/// starts by itself is mixed to its sound's end, reported there, and the
/// blocks after it mix nothing from it: it is not started again.
#[test]
fn a_sound_played_to_its_end_stays_ended() {
    // A block and a half: the sound ends inside the second frame.
    const SOUND_FRAMES: usize = 1500;
    let mut voice = Voice::playing(&constant(0.01, SOUND_FRAMES), 1.0);
    let mut mixer = Mixer::mono();
    let first = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
    // The frame's writeback, applied as the DataSystem applies it.
    voice.state = first.state_of(0);

    let ending = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
    assert_eq!(
        ending.state_of(0),
        Some(voice.ended_at(SOUND_FRAMES as f64)),
        "the lane reports the source at its sound's end"
    );
    voice.state = ending.state_of(0);

    for frame in 0..3 {
        let after = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
        assert!(
            after.block.iter().all(|sample| *sample == 0.0),
            "block {frame} after the end mixes nothing from the ended source"
        );
        assert_eq!(
            after.state_of(0),
            Some(voice.ended_at(SOUND_FRAMES as f64)),
            "block {frame} after the end: the source stays at its sound's end"
        );
        voice.state = after.state_of(0);
    }
}

/// **A one-shot at another rate ends at its sound's end.** A sound at one and
/// a half times the stream's rate reads its last frame in the block's last
/// frame: the lane reports it at its sound's end, and the state stays there,
/// with no second write.
#[test]
fn a_one_shot_at_another_rate_ends_at_its_sounds_end() {
    // 1024 stream frames read 1536 sound frames; the last one read is 1534.5.
    const SOUND_FRAMES: usize = 1535;
    let mut voice = Voice::playing(&sound(vec![0.01; SOUND_FRAMES], 72_000), 1.0);
    let at_the_end = Some(voice.ended_at(SOUND_FRAMES as f64));
    let mut mixer = Mixer::mono();

    let ending = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
    voice.state = ending.state_of(0);
    let after = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

    assert_eq!(
        (ending.state_of(0), after.state_of(0)),
        (at_the_end.clone(), at_the_end),
        "the block that read the last frame and the one after it report the sound's end"
    );
}

/// **An ended one-shot reports an ended state.** A one-shot that reads its
/// last frame in the block, or holds a state past its sound's end, is reported
/// ended at that end; the next block reports that state unchanged and mixes
/// nothing from it.
#[test]
fn an_ended_one_shot_reports_an_ended_state() {
    const SOUND_FRAMES: usize = 1500;
    let tone = constant(0.01, SOUND_FRAMES);
    for (start, how) in [
        (1000.0, "ending in the block"),
        (2000.0, "held past its end"),
    ] {
        let mut voice = Voice::playing(&tone, 1.0);
        voice.state = Some(voice.state_at(start));
        let mut mixer = Mixer::mono();

        let ending = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
        assert_eq!(
            ending.state_of(0),
            Some(voice.ended_at(SOUND_FRAMES as f64)),
            "{how}: the one-shot is reported ended at its sound's end"
        );
        voice.state = ending.state_of(0);
        let after = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

        assert!(
            after.block.iter().all(|sample| *sample == 0.0),
            "{how}: the block after the end mixes nothing from the ended one-shot"
        );
        assert_eq!(
            after.state_of(0),
            Some(voice.ended_at(SOUND_FRAMES as f64)),
            "{how}: the block after the end reports the ended state unchanged"
        );
    }
}

/// **An ended one-shot is not heard, whatever its sound's length now.** A
/// state ended before its sound's end, as when a reload made the sound longer,
/// is reported unchanged block after block, mixes nothing, and takes no voice
/// from a source still playing; it starts by itself or not.
#[test]
fn an_ended_one_shot_is_not_heard_whatever_its_sounds_length() {
    let longer = constant(0.01, 4096);
    for autoplay in [true, false] {
        let mut voice = Voice::playing(&longer, 1.0);
        voice.autoplay = autoplay;
        let ended = voice.ended_at(700.0);
        voice.state = Some(ended.clone());
        let mut mixer = Mixer::mono();
        for frame in 0..3 {
            let mixed = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
            assert!(
                mixed.block.iter().all(|sample| *sample == 0.0),
                "autoplay {autoplay}, block {frame}: the ended one-shot mixes nothing"
            );
            assert_eq!(
                mixed.state_of(0),
                Some(ended.clone()),
                "autoplay {autoplay}, block {frame}: the ended state is reported unchanged"
            );
            voice.state = mixed.state_of(0);
        }

        let loud_tone = constant(0.01, 8192);
        let mut voices: Vec<Voice> = (0..8).map(|_| Voice::playing(&loud_tone, 1.0)).collect();
        voices.push(voice.clone());
        let capped = Mixer::mono().mix(EIGHT_VOICES, view_of(None, &voices));
        let reference = Mixer::mono().mix(ALL_VOICES, view_of(None, &voices[..8]));
        assert_same_mix(
            &capped.block,
            &reference.block,
            &format!("autoplay {autoplay}: the ended one-shot takes no voice"),
        );
        assert_eq!(
            capped.state_of_voice(&voice),
            Some(ended),
            "autoplay {autoplay}: beside eight voices, the ended state is not advanced"
        );
    }
}

/// **An ended one-shot switched to looping plays from the start.** Its ended
/// state, at its sound's end or inside a sound reloaded longer, is mixed from
/// frame 0, and the state it reports is not ended.
#[test]
fn an_ended_one_shot_switched_to_looping_plays_from_the_start() {
    let track = ramp(8192);
    let fresh = Voice::playing(&track, 1.0).looping();
    let from_the_start = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&fresh)));
    for autoplay in [true, false] {
        for end in [8192.0, 4096.0] {
            let mut voice = fresh.clone();
            voice.autoplay = autoplay;
            voice.state = Some(voice.ended_at(end));

            let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

            assert_same_mix(
                &mixed.block,
                &from_the_start.block,
                &format!("autoplay {autoplay}, ended at {end}: the loop plays from frame 0"),
            );
            assert_eq!(
                mixed.state_of(0),
                Some(voice.state_at(1024.0)),
                "autoplay {autoplay}, ended at {end}: the state it reports is not ended"
            );
        }
    }
}

/// **Only a one-shot that ended reports an ended state**: mixed, wrapping
/// around a loop or virtual, every other state the lane reports is not ended.
#[test]
fn only_a_one_shot_that_ended_reports_an_ended_state() {
    const BLIP: usize = 6;
    const VIRTUAL_BLIP: usize = 9;
    let loud_tone = constant(0.01, 8192);
    let blip = constant(0.01, 64);
    let short_loop = constant(0.01, 100);
    let quiet = sine(8192, 44_100);
    let mut voices: Vec<Voice> = (0..6).map(|_| Voice::playing(&loud_tone, 1.0)).collect();
    voices.push(Voice::playing(&blip, 1.0));
    voices.push(Voice::playing(&short_loop, 1.0).looping());
    voices.push(Voice::playing(&quiet, 0.05));
    voices.push(Voice::playing(&blip, 0.05));
    let kind = |k: usize| match k {
        0..=5 => "mixed",
        BLIP => "mixed, ending in the frame",
        7 => "mixed, wrapping around its loop",
        8 => "virtual",
        _ => "virtual, ending in the frame",
    };

    let mixed = Mixer::mono().mix(EIGHT_VOICES, view_of(None, &voices));

    for k in 0..voices.len() {
        let state = mixed
            .state_of(k)
            .unwrap_or_else(|| panic!("source {k} ({}) reports a state", kind(k)));
        assert_eq!(
            state.ended,
            k == BLIP || k == VIRTUAL_BLIP,
            "source {k} ({}): whether its state is ended",
            kind(k)
        );
    }
}

/// **A sound swapped on an ended source does not resume at the old end.** A
/// source started by its state plays its short sound to the end; its sound
/// is then swapped for a longer one, its state left alone. Playing again
/// takes a reset, so the new sound is not started midway, at the cursor the
/// old sound ended at.
#[test]
fn a_sound_swapped_on_an_ended_source_does_not_resume_at_the_old_end() {
    let mut voice = Voice::playing(&constant(0.01, 64), 1.0).stopped();
    voice.state = Some(voice.state_at(0.0));
    let mut mixer = Mixer::mono();
    let ended = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
    assert_eq!(
        ended.state_of(0),
        Some(voice.ended_at(64.0)),
        "the premise: the short sound ended"
    );
    voice.state = ended.state_of(0);

    voice.sound = constant(0.01, 4096);
    let swapped = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

    assert!(
        swapped.block.iter().all(|sample| *sample == 0.0),
        "the new sound plays from frame {} of its own, where the old one ended",
        voice.state.as_ref().map_or(0.0, |state| state.cursor)
    );
}

/// **A state for another sound starts an autoplay source from the start.**
///
/// Whatever cursor the stale state holds, inside the source's own sound or
/// past its end, the source is mixed from its sound's first frame, and its new
/// state names its sound.
#[test]
fn a_state_for_another_sound_starts_an_autoplay_source_from_the_start() {
    let track = ramp(8192);
    let fresh = Voice::playing(&track, 1.0);
    let from_the_start = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&fresh)));
    for cursor in [4096.0, 10_000.0] {
        let mut voice = fresh.clone();
        voice.state = Some(PlaybackState::at(
            AssetUUID::new_v5("sounds/another.wav"),
            cursor,
        ));

        let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

        assert_same_mix(
            &mixed.block,
            &from_the_start.block,
            &format!("a state at {cursor} in another sound: the source plays its own from frame 0"),
        );
        assert_eq!(
            mixed.state_of(0),
            Some(voice.state_at(1024.0)),
            "a state at {cursor} in another sound: the new state names the source's sound"
        );
    }
}

/// **A state for another sound leaves a source silent.**
///
/// A source that does not play by itself, holding the state of a sound other
/// than its own, mixes nothing and is reported stopped, so the stale state goes.
#[test]
fn a_state_for_another_sound_leaves_a_source_silent() {
    let mut voice = Voice::playing(&constant(0.01, 4096), 1.0).stopped();
    voice.state = Some(PlaybackState::at(
        AssetUUID::new_v5("sounds/another.wav"),
        0.0,
    ));

    let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));

    assert!(
        mixed.block.iter().all(|sample| *sample == 0.0),
        "the source mixes nothing from a state for another sound"
    );
    assert_eq!(
        mixed.state_of(0),
        None,
        "the source is reported stopped, so its stale state goes"
    );
}

/// **Every reported state names the source's sound**: mixed, virtual, ending
/// in the frame or ended before it.
#[test]
fn every_reported_state_names_the_sources_sound() {
    // A sound of its own per voice, so each update is found by its sound,
    // whatever the view's order.
    let mut voices: Vec<Voice> = (0..7)
        .map(|_| Voice::playing(&constant(0.01, 8192), 1.0))
        .collect();
    voices.push(Voice::playing(&constant(0.01, 64), 1.0));
    voices.push(Voice::playing(&sine(8192, 44_100), 0.05));
    let mut ended = Voice::playing(&constant(0.01, 32), 1.0);
    ended.state = Some(ended.ended_at(32.0));
    voices.push(ended);
    let kind = |k: usize| match k {
        0..=6 => "mixed",
        7 => "mixed, ending in the frame",
        8 => "virtual",
        _ => "ended before the frame",
    };

    let mixed = Mixer::mono().mix(EIGHT_VOICES, view_of(None, &voices));

    for (k, voice) in voices.iter().enumerate() {
        let state = mixed
            .state_of_voice(voice)
            .unwrap_or_else(|| panic!("source {k} ({}) reports a state", kind(k)));
        assert_eq!(
            state.sound,
            sound_uuid(&voice.sound),
            "source {k} ({}): its state names its sound",
            kind(k)
        );
    }
}

/// A source whose sound holds nothing — a placeholder asset, no channel — is
/// reported stopped, and the others still play.
#[test]
fn an_empty_sound_stops_without_breaking_the_mix() {
    let voices = [
        Voice::playing(&empty(), 1.0),
        Voice::playing(&constant(0.01, 4096), 1.0),
    ];

    let mixed = Mixer::mono().mix(EIGHT_VOICES, view_of(None, &voices));

    mixed.recorded();
    assert_eq!(mixed.state_of(0), None, "the empty source stopped");
    assert!(mixed.cursor_of(1) > 0.0, "the other source played");
    assert!(
        mixed.block.iter().all(|sample| sample.is_finite()),
        "the mix holds no NaN"
    );
}

/// No View on the bus — no `AudioFlow` ran — refuses the lane for the frame,
/// naming the bus; nothing reaches the mix bus.
#[test]
fn the_lane_is_refused_without_an_audio_view() {
    let mixed = Mixer::stereo().mix_without_view(EIGHT_VOICES);

    match &mixed.run.outcome {
        RunOutcome::Refused(refusal) => {
            assert_eq!(refusal.source, SourceKind::Bus);
            assert_eq!(refusal.reason, Reason::Missing);
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(mixed.blocks, 0, "nothing was mixed");
}

/// No mix bus in the runtime refuses the lane for the frame, naming the
/// resource.
#[test]
fn the_lane_is_refused_without_a_mix_bus() {
    let voices = [Voice::playing(&constant(0.01, 4096), 1.0)];

    let mixed = Mixer::without_mix_bus().mix(EIGHT_VOICES, view_of(None, &voices));

    match &mixed.run.outcome {
        RunOutcome::Refused(refusal) => {
            assert_eq!(refusal.source, SourceKind::Resource);
            assert_eq!(refusal.reason, Reason::Missing);
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// **The block pushed to the mix bus is finite**, whatever one source holds: a
/// source at a NaN place, mixed beside an ordinary one, never turns the block
/// the device plays into NaN, silencing every other source with it.
#[test]
fn the_block_pushed_to_the_mix_bus_is_finite() {
    let tone = constant(0.01, 8192);
    let voices = [
        Voice::playing(&tone, 1.0).at(Vec3::new(1.0, 0.0, 0.0)),
        Voice::playing(&tone, 1.0).at(Vec3::new(2.0, 0.0, 0.0)),
    ];
    let mut view = view_of(Some(Vec3::ZERO), &voices);
    view.sources[1].position = Vec3::new(f32::NAN, 0.0, 0.0);

    let mixed = Mixer::stereo().mix(ALL_VOICES, view);

    mixed.recorded();
    let poisoned = mixed.block.iter().filter(|s| !s.is_finite()).count();
    assert_eq!(
        poisoned,
        0,
        "{poisoned} of {} samples pushed to the bus are not finite",
        mixed.block.len()
    );
}

/// **A voice plays at its sound's rate however far into it it is.** A
/// minute-long 44.1 kHz track mixed on a 48 kHz stream, fifty seconds in,
/// advances one block of the stream's frames resampled: 1024 × 44.1 / 48.
#[test]
fn a_voice_deep_in_a_long_track_plays_at_its_sample_rate() {
    let track = sound(vec![0.001; 44_100 * 60], 44_100);
    let start = 44_100.0 * 50.0;
    let mut voice = Voice::playing(&track, 1.0);
    voice.state = Some(voice.state_at(start));

    let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, &[voice]));

    let advanced = mixed.cursor_of(0) - start;
    let expected = 1024.0 * 44_100.0 / 48_000.0;
    assert!(
        (advanced - expected).abs() < 0.5,
        "the voice advanced {advanced} frames in one block; at its rate it is {expected}"
    );
}

/// **A voice keeps its rate deep into a long track.** A seven-minute 44.1 kHz
/// track on a 48 kHz stream, six minutes twenty in: forty-seven blocks of the
/// stream — about a second — advance it forty-seven blocks resampled, give or
/// take a frame, not a frame lost or gained each block.
#[test]
fn a_voice_keeps_its_rate_for_a_second_deep_in_a_seven_minute_track() {
    const BLOCKS: usize = 47;
    let track = sound(vec![0.001; 44_100 * 420], 44_100);
    let start = f64::from(1u32 << 24);
    let mut voice = Voice::playing(&track, 1.0);
    voice.state = Some(voice.state_at(start));
    let mut mixer = Mixer::mono();

    for _ in 0..BLOCKS {
        let mixed = mixer.mix(ALL_VOICES, view_of(None, std::slice::from_ref(&voice)));
        voice.state = mixed.state_of(0);
    }

    let advanced = voice.state.as_ref().expect("the track still plays").cursor - start;
    let expected = BLOCKS as f64 * 1024.0 * 44_100.0 / 48_000.0;
    assert!(
        (advanced - expected).abs() < 1.0,
        "the voice advanced {advanced} frames in {BLOCKS} blocks; at its rate it is {expected}"
    );
}

/// **A state at no number silences no other source.**
///
/// A looping source brought back from a game save at a cursor that is not a
/// number mixes no NaN into the block: the other sources are still heard.
#[test]
fn a_state_at_no_number_silences_no_other_source() {
    let tone = constant(0.01, 4096);
    let mut broken = Voice::playing(&constant(0.01, 4096), 1.0).looping();
    broken.state = Some(broken.state_at(f64::NAN));
    let heard = Voice::playing(&tone, 1.0);

    let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, &[broken, heard]));

    assert!(
        mixed.block.iter().all(|sample| *sample > 0.0),
        "the source at no number must not silence the one beside it"
    );
}

/// **A state at no number counts as none.** A source whose held cursor is NaN
/// or infinite starts as if it held no state: from its sound's first frame
/// when it plays by itself, reporting a state at a number; silent and
/// reported stopped otherwise.
#[test]
fn a_state_at_no_number_counts_as_none() {
    let track = ramp(4096);
    let fresh = Voice::playing(&track, 1.0);
    let from_the_start = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&fresh)));
    for cursor in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut autoplay = fresh.clone();
        autoplay.state = Some(autoplay.state_at(cursor));
        let mut stopped = fresh.clone().stopped();
        stopped.state = Some(stopped.state_at(cursor));

        let started = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&autoplay)));
        let silent = Mixer::mono().mix(ALL_VOICES, view_of(None, std::slice::from_ref(&stopped)));

        assert_same_mix(
            &started.block,
            &from_the_start.block,
            &format!("a state at {cursor}: the autoplay source plays from frame 0"),
        );
        assert_eq!(
            started.state_of(0),
            Some(autoplay.state_at(1024.0)),
            "a state at {cursor}: the autoplay source reports a state at a number"
        );
        assert!(
            silent.block.iter().all(|sample| *sample == 0.0),
            "a state at {cursor}: a source not playing by itself mixes nothing"
        );
        assert_eq!(
            silent.state_of(0),
            None,
            "a state at {cursor}: a source not playing by itself is reported stopped"
        );
    }
}

/// **A state waits for its sound to land.** While a source's sound has no
/// frames, not in the store yet or an empty copy, a state it holds for that
/// sound is reported unchanged, playing or ended, and nothing is mixed; a
/// source holding no state, or a state for another sound, reports `None`.
#[test]
fn a_state_waits_for_its_sound_to_land() {
    let mut playing = Voice::playing(&ramp(4096), 1.0).not_landed();
    playing.state = Some(playing.state_at(400.0));
    let mut ended = Voice::playing(&ramp(4096), 1.0).not_landed();
    ended.state = Some(ended.ended_at(4096.0));
    let mut resumed = Voice::playing(&ramp(4096), 1.0).not_landed().stopped();
    resumed.state = Some(resumed.state_at(900.0));
    let mut on_an_empty_copy = Voice::playing(&empty(), 1.0);
    on_an_empty_copy.state = Some(on_an_empty_copy.state_at(10.0));
    let without_state = Voice::playing(&ramp(4096), 1.0).not_landed();
    let mut stale = Voice::playing(&ramp(4096), 1.0).not_landed().stopped();
    stale.state = Some(PlaybackState::at(
        AssetUUID::new_v5("sounds/another.wav"),
        400.0,
    ));
    let voices = [
        playing,
        ended,
        resumed,
        on_an_empty_copy,
        without_state,
        stale,
    ];
    let what = [
        "a playing state, its sound not landed",
        "an ended state, its sound not landed",
        "a state of a source not playing by itself, its sound not landed",
        "a state on an empty copy of its sound",
        "no state, its sound not landed",
        "a state for another sound",
    ];

    let mixed = Mixer::mono().mix(ALL_VOICES, view_of(None, &voices));

    assert!(
        mixed.block.iter().all(|sample| *sample == 0.0),
        "no source whose sound has no frames is heard"
    );
    for (voice, what) in voices.iter().zip(what).take(4) {
        assert_eq!(
            mixed.state_of_voice(voice),
            voice.state.clone(),
            "{what}: the held state is reported unchanged"
        );
    }
    for (voice, what) in voices.iter().zip(what).skip(4) {
        assert_eq!(mixed.state_of_voice(voice), None, "{what}: reported `None`");
    }
}
