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

//! The frames an epoch's journal entry sums up: which journal they are kept
//! for, and what is said of them.

use super::*;
use crate::dcc_service::epoch_frames::EpochFrames;
use khora_core::agent::gorna::FrameSummary;
use std::time::Instant;

/// The target every summary counts against.
const TARGET: Duration = ms(16);

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Frames following a journal begun at `journal`, none kept.
fn following(journal: Instant) -> EpochFrames {
    let mut frames = EpochFrames::default();
    frames.follow(Some(journal));
    frames
}

/// **A frame run while no journal is followed is ignored**, before any journal
/// as after one was left; a journal followed next holds none of them.
#[test]
fn a_frame_run_under_no_journal_is_ignored() {
    let journal = Instant::now();
    let mut frames = EpochFrames::default();
    frames.push(ms(10));
    assert_eq!(frames.take(TARGET), FrameSummary::default());

    frames.push(ms(10));
    frames.follow(Some(journal));
    assert_eq!(frames.take(TARGET), FrameSummary::default());

    frames.push(ms(10));
    frames.follow(None);
    frames.push(ms(10));
    frames.follow(Some(journal));
    assert_eq!(frames.take(TARGET), FrameSummary::default());
}

/// **Following the same journal again keeps its frames.**
#[test]
fn the_same_journal_keeps_its_frames() {
    let journal = Instant::now();
    let mut frames = following(journal);
    frames.push(ms(10));

    frames.follow(Some(journal));
    frames.push(ms(12));

    assert_eq!(frames.take(TARGET).count, 2);
}

/// **Another journal starts from no frame**: it holds only those run since it
/// is followed.
#[test]
fn another_journal_starts_from_no_frame() {
    let first = Instant::now();
    let mut frames = following(first);
    frames.push(ms(30));

    frames.follow(Some(first + ms(1)));
    frames.push(ms(10));

    let summary = frames.take(TARGET);
    assert_eq!((summary.count, summary.worst), (1, ms(10)));
}

/// **Clearing forgets the frames and keeps the journal**: the frames run next
/// are kept, and following the same journal again leaves them.
#[test]
fn clearing_forgets_the_frames_and_keeps_the_journal() {
    let journal = Instant::now();
    let mut frames = following(journal);
    frames.push(ms(30));

    frames.clear();
    frames.push(ms(10));
    frames.follow(Some(journal));

    let summary = frames.take(TARGET);
    assert_eq!((summary.count, summary.worst), (1, ms(10)));
}

/// **Taking sums the frames up and empties them.**
///
/// 10, 16, 30 and 20 ms against 16 ms: 4 frames, 2 of them over (the one at
/// the target is not), 30 ms the worst, 19 ms the mean. Taken again, nothing is
/// left; the journal is still followed.
#[test]
fn taking_sums_the_frames_up_and_empties_them() {
    let mut frames = following(Instant::now());
    for time in [10, 16, 30, 20] {
        frames.push(ms(time));
    }

    assert_eq!(
        frames.take(TARGET),
        FrameSummary {
            count: 4,
            over_target: 2,
            worst: ms(30),
            mean: ms(19),
        }
    );
    assert_eq!(frames.take(TARGET), FrameSummary::default(), "emptied");

    frames.push(ms(10));
    assert_eq!(frames.take(TARGET).count, 1, "still followed");
}

/// **No frame sums up to zeros**, the mean included.
#[test]
fn no_frame_sums_up_to_zeros() {
    let mut frames = following(Instant::now());

    assert_eq!(
        frames.take(TARGET),
        FrameSummary {
            count: 0,
            over_target: 0,
            worst: Duration::ZERO,
            mean: Duration::ZERO,
        }
    );
}
