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

//! The video memory the device has allocated.

use std::sync::atomic::{AtomicU64, Ordering};

/// The bytes of video memory held, and the most held or reported at once.
#[derive(Debug, Default)]
pub(super) struct VramCounters {
    held: AtomicU64,
    /// The most held at once.
    peak: AtomicU64,
    /// The most a report has said in use: the platform's count included, which
    /// sees more than Khora allocates.
    reported: AtomicU64,
}

impl VramCounters {
    /// Counts `bytes` as allocated.
    pub(super) fn allocated(&self, bytes: u64) {
        let before = self.held.fetch_add(bytes, Ordering::Relaxed);
        self.peak.fetch_max(before + bytes, Ordering::Relaxed);
    }

    /// Counts `bytes`, allocated before, as freed.
    pub(super) fn freed(&self, bytes: u64) {
        self.held.fetch_sub(bytes, Ordering::Relaxed);
    }

    /// Returns the bytes held.
    pub(super) fn held(&self) -> u64 {
        self.held.load(Ordering::Relaxed)
    }

    /// Returns the most video memory in use at once, `current` included.
    ///
    /// `current` is what a report says is in use, which the platform may count
    /// above what is held; it is remembered, so a peak never falls.
    pub(super) fn reported_peak(&self, current: u64) -> u64 {
        let reported = self.reported.fetch_max(current, Ordering::Relaxed);
        (reported.max(current)).max(self.peak.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The peak is the most held at once, not the sum of what was allocated
    /// nor what is held in the end.
    #[test]
    fn the_vram_peak_is_the_most_held_at_once() {
        let vram = VramCounters::default();
        assert_eq!((vram.held(), vram.reported_peak(0)), (0, 0));

        vram.allocated(100);
        vram.allocated(50);
        assert_eq!(vram.held(), 150);

        vram.freed(120);
        vram.allocated(10);
        assert_eq!(vram.held(), 40);
        assert_eq!(
            vram.reported_peak(vram.held()),
            150,
            "what was held at once before the free"
        );
    }

    /// A report above what is held raises the peak, and none lowers it.
    ///
    /// The platform counts what the device does not allocate.
    #[test]
    fn a_reported_vram_peak_never_falls() {
        let vram = VramCounters::default();
        vram.allocated(100);

        assert_eq!(vram.reported_peak(400), 400, "the report's own figure");
        assert_eq!(vram.reported_peak(250), 400, "a lower report");
        vram.allocated(200);
        assert_eq!(vram.reported_peak(300), 400, "300 held, under the peak");
        vram.allocated(200);
        assert_eq!(
            vram.reported_peak(0),
            500,
            "500 held, whatever the report says"
        );
        assert_eq!(vram.held(), 500, "a report changes nothing held");
    }
}
