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

//! [`PlaybackState`], where a source is in its sound.

use crate::ecs::FieldProblem;
use khora_core::asset::AssetUUID;
use khora_core::problems::ProblemSeverity;
use khora_macros::Component;

/// Where a playing sound is in its samples, written back from the audio mixing lane.
///
/// Runtime state: never in a scene, kept by a game save so a loaded game
/// resumes each sound where it was. Added when its entity's `AudioSource` first
/// plays and kept: a one-shot that ended holds its cursor at the sound's end,
/// so it is not started again. Kept apart from the source, so a source that
/// plays is not written every frame: what its author set changes only when edited.
#[derive(Debug, Clone, Default, PartialEq, Component)]
#[component(domain = Audio, provenance = Runtime, resumable, check = PlaybackState::check)]
pub struct PlaybackState {
    /// The sound this state is a position in, by uuid.
    ///
    /// A state naming another sound than its source's counts as none.
    pub sound: AssetUUID,
    /// The position in the sample data, in frames.
    ///
    /// An `f64`: in `f32`, a block's advance rounds once a track runs past a
    /// few minutes, and the voice drifts off its rate.
    pub cursor: f64,
    /// Whether the sound played to its end without looping.
    ///
    /// An ended state is not heard and not advanced while its source does not
    /// loop, whatever the sound's length now.
    pub ended: bool,
}

impl PlaybackState {
    /// Returns the state of a sound playing at `cursor` in `sound`.
    pub fn at(sound: AssetUUID, cursor: f64) -> Self {
        Self {
            sound,
            cursor,
            ended: false,
        }
    }

    /// Returns the state of `sound` played to its end, `cursor` being that end.
    pub fn ended(sound: AssetUUID, cursor: f64) -> Self {
        Self {
            sound,
            cursor,
            ended: true,
        }
    }

    /// Returns the state's problems as `Error` [`FieldProblem`]s: a cursor that is
    /// not a finite number, on the field `cursor`.
    pub fn check(&self) -> Vec<FieldProblem> {
        if self.cursor.is_finite() {
            return Vec::new();
        }
        vec![FieldProblem {
            field: "cursor",
            severity: ProblemSeverity::Error,
            message: format!(
                "the cursor must be a finite number (it is {}); the source plays as if it had no state",
                self.cursor
            ),
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::{AssetRef, AudioSource, World};
    use crate::scene::registration_for;
    use khora_core::problems::ProblemSeverity;
    use std::any::TypeId;

    /// The uuid of the sound every state below is in.
    fn bell() -> AssetUUID {
        AssetUUID::new_v5("sounds/bell.wav")
    }

    /// `at` builds a state still playing, `ended` one played to its end.
    #[test]
    fn a_state_at_a_cursor_has_not_ended_and_an_ended_one_has() {
        assert_eq!(
            PlaybackState::at(bell(), 12.5),
            PlaybackState {
                sound: bell(),
                cursor: 12.5,
                ended: false,
            }
        );
        assert_eq!(
            PlaybackState::ended(bell(), 64.0),
            PlaybackState {
                sound: bell(),
                cursor: 64.0,
                ended: true,
            }
        );
    }

    /// **A playback state at no number is reported** on its field `cursor`.
    ///
    /// A NaN or infinite cursor is one `Error`; a finite one, playing or
    /// ended, reports nothing.
    #[test]
    fn a_playback_state_at_no_number_is_reported() {
        for cursor in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for state in [
                PlaybackState::at(bell(), cursor),
                PlaybackState::ended(bell(), cursor),
            ] {
                let check = state.check();
                assert_eq!(check.len(), 1, "check of {state:?}: {check:?}");
                assert_eq!(check[0].field, "cursor", "field of {state:?}");
                assert_eq!(
                    check[0].severity,
                    ProblemSeverity::Error,
                    "severity of {state:?}"
                );
                assert!(
                    !check[0].message.is_empty(),
                    "{state:?}: the problem says what is wrong"
                );
            }
        }
        for state in [
            PlaybackState::at(bell(), 0.0),
            PlaybackState::at(bell(), 1234.5),
            PlaybackState::ended(bell(), 64.0),
        ] {
            assert!(
                state.check().is_empty(),
                "{state:?} is usable: {:?}",
                state.check()
            );
        }
    }

    /// The registration runs the state's check over a world: a held state at
    /// no number is found on its entity, by the field `cursor`.
    #[test]
    fn a_playback_state_declares_its_check() {
        let registration = registration_for(TypeId::of::<PlaybackState>())
            .expect("PlaybackState registers itself");
        let check = registration
            .check
            .expect("PlaybackState declares its check");
        let mut world = World::new();
        let broken = world.spawn((
            AudioSource::new(AssetRef::Asset(bell())),
            PlaybackState::at(bell(), f64::NAN),
        ));
        world.spawn((
            AudioSource::new(AssetRef::Asset(bell())),
            PlaybackState::at(bell(), 10.0),
        ));

        let found = check(&world);

        let fields: Vec<_> = found
            .iter()
            .map(|(entity, problem)| (*entity, problem.field))
            .collect();
        assert_eq!(fields, [(broken, "cursor")]);
    }
}
