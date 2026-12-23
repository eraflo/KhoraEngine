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

//! The buffers frames run on: each frame starts from an empty bus and deck, and the
//! last finished frame's deck is the one the host drains.

use crate::scheduler::buffers::FrameBuffers;
use khora_core::lane::io::FrameId;
use khora_core::lane::{LaneBus, OutputDeck};
use std::sync::Arc;

/// What a frame publishes on its bus.
struct View(u32);

/// What a frame writes in its deck.
#[derive(Debug, Default, PartialEq)]
struct Written(u32);

/// What the host writes in a deck it was given.
#[derive(Debug, Default, PartialEq)]
struct HostLeft(u32);

/// Runs a frame publishing and writing `value`; returns the bus it ran on, still held.
fn frame_of(buffers: &mut FrameBuffers, value: u32) -> Arc<LaneBus> {
    let (mut bus, mut deck) = buffers.start();
    bus.publish(View(value));
    deck.slot::<Written>().0 = value;
    let bus = Arc::new(bus);
    buffers.finish(Arc::clone(&bus), deck);
    bus
}

/// **A frame starts from an empty bus and deck, whatever was left in them.** Over four
/// frames, neither what each frame published and wrote nor what the host left in the
/// last deck, drained by no one, is in the next frame's: no slot, no view, no write
/// recorded.
#[test]
fn a_frame_starts_from_an_empty_bus_and_deck_whatever_was_left() {
    let mut buffers = FrameBuffers::default();
    for frame in 0..4 {
        let (mut bus, mut deck) = buffers.start();
        assert!(bus.is_empty(), "frame {frame}: {bus:?}");
        assert!(deck.is_empty(), "frame {frame}: {deck:?}");
        assert_eq!(deck.drain_written(), Vec::new(), "frame {frame}");

        bus.publish(View(frame));
        deck.slot::<Written>().0 = frame;
        buffers.finish(Arc::new(bus), deck);
        buffers.deck_mut().slot::<HostLeft>().0 = frame;
    }
}

/// **The deck handed to the host is the last finished frame's.** Empty before any
/// frame, it holds what the frame just finished wrote, and still does while the next
/// frame runs, until that one finishes.
#[test]
fn the_deck_handed_out_is_the_last_finished_frames() {
    let mut buffers = FrameBuffers::default();
    assert!(buffers.deck_mut().is_empty(), "no frame finished");

    for frame in 1..4 {
        frame_of(&mut buffers, frame);
        assert_eq!(buffers.deck_mut().get(), Some(&Written(frame)));
    }

    let (bus, mut deck) = buffers.start();
    deck.slot::<Written>().0 = 9;
    assert_eq!(
        buffers.deck_mut().get(),
        Some(&Written(3)),
        "the frame under way is not finished"
    );
    buffers.finish(Arc::new(bus), deck);
    assert_eq!(buffers.deck_mut().take::<Written>(), Written(9));
    assert!(buffers.deck_mut().is_empty(), "drained, the slot is gone");
}

/// **A bus still held is not reused.** A bus nobody holds any more is the next frame's,
/// emptied: it keeps the frame number it was stamped with. One a run off the frame still
/// holds keeps its view, and the next frame gets another.
#[test]
fn a_bus_still_held_is_not_reused() {
    let mut buffers = FrameBuffers::default();
    let (mut bus, deck) = buffers.start();
    bus.set_frame(FrameId(7));
    bus.publish(View(1));
    buffers.finish(Arc::new(bus), deck);

    let (mut bus, deck) = buffers.start();
    assert_eq!(bus.frame(), FrameId(7), "held by no one, it is reused");
    assert!(!bus.contains::<View>(), "emptied");
    bus.publish(View(2));
    let held = Arc::new(bus);
    buffers.finish(Arc::clone(&held), deck);

    let (bus, deck) = buffers.start();
    assert_eq!(bus.frame(), FrameId::default(), "another bus");
    assert!(bus.is_empty());
    assert_eq!(held.get::<View>().map(|view| view.0), Some(2));
    buffers.finish(Arc::new(bus), deck);
}

/// **What a frame hands in replaces the last deck whole.** A frame finishing with a deck
/// of its own, not the one it was given, leaves that deck to the host and nothing of the
/// earlier ones to the next frame.
#[test]
fn a_frame_may_finish_with_a_deck_of_its_own() {
    let mut buffers = FrameBuffers::default();
    frame_of(&mut buffers, 1);

    let mut own = OutputDeck::new();
    own.slot::<HostLeft>().0 = 2;
    buffers.finish(Arc::new(LaneBus::new()), own);

    assert_eq!(buffers.deck_mut().get(), Some(&HostLeft(2)));
    assert!(!buffers.deck_mut().contains::<Written>());
    let (_, deck) = buffers.start();
    assert!(deck.is_empty(), "{deck:?}");
}
