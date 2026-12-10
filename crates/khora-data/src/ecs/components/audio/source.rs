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

//! [`AudioSource`], an entity that emits sound.

use khora_macros::Component;

use crate::assets::SoundData;
use crate::ecs::AssetRef;

/// The priority a source has unless its author gave it another.
pub const DEFAULT_PRIORITY: u8 = 128;

/// A sound emitted from its entity's position, heard through the `AudioListener`.
///
/// Where it is in its sound while it plays is its entity's [`PlaybackState`](super::PlaybackState).
#[derive(Debug, Clone, Component)]
#[component(domain = Audio)]
pub struct AudioSource {
    /// The sound to play; `None` plays nothing.
    pub sound: Option<AssetRef<SoundData>>,
    /// The gain applied to the sound: `1.0` plays it as recorded, `0.0` silences it.
    pub volume: f32,
    /// Whether the sound starts over when it ends.
    pub looping: bool,
    /// Whether the sound starts playing as soon as the component is added.
    pub autoplay: bool,
    /// Which sources keep a voice when more play than the mixer has voices for.
    ///
    /// A higher priority wins however loud the others are; equal priorities
    /// are ranked by loudness at the listener. Default [`DEFAULT_PRIORITY`] (128).
    pub priority: u8,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            sound: None,
            volume: 1.0,
            looping: false,
            autoplay: false,
            priority: DEFAULT_PRIORITY,
        }
    }
}

impl AudioSource {
    /// Creates a source of `sound` at full volume that plays as soon as it is added.
    pub fn new(sound: AssetRef<SoundData>) -> Self {
        Self {
            sound: Some(sound),
            volume: 1.0,
            looping: false,
            autoplay: true,
            priority: DEFAULT_PRIORITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;

    use super::*;

    /// A source an author gave no priority sits in the middle of the range,
    /// whichever way it was made.
    #[test]
    fn a_source_has_the_default_priority_unless_given_one() {
        assert_eq!(AudioSource::default().priority, DEFAULT_PRIORITY);
        assert_eq!(
            AudioSource::new(AssetRef::Asset(AssetUUID::new())).priority,
            DEFAULT_PRIORITY
        );
    }

    /// A new source names the sound it was made with; a default one names none.
    #[test]
    fn a_source_names_the_sound_it_was_made_with() {
        let sound = AssetUUID::new_v5("sounds/bell.wav");
        assert_eq!(
            AudioSource::new(AssetRef::Asset(sound)).sound,
            Some(AssetRef::Asset(sound))
        );
        assert_eq!(AudioSource::default().sound, None);
    }
}
