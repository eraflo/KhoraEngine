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

//! The deck and the bus a frame fills, reused from one frame to the next.

use khora_core::lane::{LaneBus, OutputDeck};
use std::sync::Arc;

/// The buffers frames are run on: the last frame's deck, and those the next one starts from.
#[derive(Default)]
pub(super) struct FrameBuffers {
    /// The last frame's output deck, kept for the engine's I/O boundary to drain.
    deck: OutputDeck,
    /// The deck the next frame writes into.
    spare_deck: OutputDeck,
    /// The bus the next frame publishes on, when no work off the frame held it.
    spare_bus: Option<LaneBus>,
}

impl FrameBuffers {
    /// Returns the bus and the deck of a new frame, both empty.
    pub(super) fn start(&mut self) -> (LaneBus, OutputDeck) {
        let bus = self.spare_bus.take().unwrap_or_default();
        (bus, std::mem::take(&mut self.spare_deck))
    }

    /// Keeps `deck` as the last frame's, and what can be reused for the next frame.
    ///
    /// What was left in the deck kept before is dropped. A `bus` still held elsewhere is
    /// left to its holder.
    pub(super) fn finish(&mut self, bus: Arc<LaneBus>, deck: OutputDeck) {
        let mut previous = std::mem::replace(&mut self.deck, deck);
        previous.clear();
        self.spare_deck = previous;
        // A run off the frame may still read this bus: then it is not reused.
        if let Ok(mut bus) = Arc::try_unwrap(bus) {
            bus.clear();
            self.spare_bus = Some(bus);
        }
    }

    /// Returns the last finished frame's deck.
    pub(super) fn deck_mut(&mut self) -> &mut OutputDeck {
        &mut self.deck
    }
}
