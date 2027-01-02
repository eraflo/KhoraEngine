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

//! The change events a watched root lets through each second.

use std::time::{Duration, Instant};

/// How long a burst that dropped events must be quiet before its rescan.
const QUIET: Duration = Duration::from_secs(1);

/// A token bucket of the change events a watched root lets through each second.
///
/// Past it, events are dropped; once the burst has been quiet a second, one
/// rescan is due.
#[derive(Debug)]
pub struct EventBudget {
    per_second: f64,
    /// The events that may pass now.
    tokens: f64,
    /// When the tokens were last counted.
    counted: Option<Instant>,
    /// When a change was last lost, until the rescan it calls for is taken.
    lost: Option<Instant>,
}

impl EventBudget {
    /// Returns a budget of `per_second` events a second, full at first; at 0, nothing passes.
    pub fn new(per_second: u32) -> Self {
        let per_second = f64::from(per_second);
        Self {
            per_second,
            tokens: per_second,
            counted: None,
            lost: None,
        }
    }

    /// Returns whether an event at `now` is let through.
    pub fn admit(&mut self, now: Instant) -> bool {
        if let Some(counted) = self.counted {
            let refilled = now.saturating_duration_since(counted).as_secs_f64() * self.per_second;
            self.tokens = (self.tokens + refilled).min(self.per_second);
        }
        self.counted = Some(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            self.lose(now);
            false
        }
    }

    /// Notes that a change was lost at `now`, as a drop by [`admit`](Self::admit) does.
    ///
    /// It takes nothing from the budget.
    pub fn lose(&mut self, now: Instant) {
        self.lost = Some(now);
    }

    /// Returns whether a rescan is due at `now`: true once, when nothing
    /// was lost for a second after a loss.
    pub fn take_rescan(&mut self, now: Instant) -> bool {
        match self.lost {
            Some(lost) if now.saturating_duration_since(lost) >= QUIET => {
                self.lost = None;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Lets events through at `now` until one is dropped; how many were.
    fn exhaust(budget: &mut EventBudget, now: Instant) -> usize {
        let mut admitted = 0;
        while budget.admit(now) {
            admitted += 1;
            assert!(admitted <= 4096, "a budget lets a finite number through");
        }
        admitted
    }

    /// **A flood of watcher events collapses into a rescan.**
    ///
    /// 512 events in a second pass, the 513th is dropped; exactly one rescan
    /// is due once the burst has been quiet a second, then events pass again.
    #[test]
    fn a_flood_of_watcher_events_collapses_into_a_rescan() {
        let start = Instant::now();
        let mut budget = EventBudget::new(512);

        for event in 0..512 {
            assert!(budget.admit(start), "event {event} of the first 512");
        }
        assert!(!budget.admit(start), "the 513th in the same second");

        assert!(!budget.take_rescan(start), "no rescan while dropping");
        assert!(
            !budget.take_rescan(start + Duration::from_millis(999)),
            "none before the burst has been quiet a second"
        );
        assert!(
            budget.take_rescan(start + Duration::from_millis(1001)),
            "one rescan once it has"
        );
        assert!(
            !budget.take_rescan(start + Duration::from_millis(1002)),
            "and only one"
        );
        assert!(!budget.take_rescan(start + Duration::from_secs(5)));
        assert!(
            budget.admit(start + Duration::from_secs(5)),
            "a quiet budget lets events through again"
        );
    }

    /// Events that never exceed the budget ask for no rescan.
    #[test]
    fn events_within_the_budget_ask_for_no_rescan() {
        let start = Instant::now();
        let mut budget = EventBudget::new(512);
        for millis in 0..100 {
            assert!(budget.admit(start + Duration::from_millis(millis)));
        }

        assert!(!budget.take_rescan(start + Duration::from_secs(2)));
    }

    /// An event dropped during the quiet second starts the second again: the
    /// rescan waits a second after the last drop.
    #[test]
    fn a_drop_during_the_quiet_second_delays_the_rescan() {
        let start = Instant::now();
        let mut budget = EventBudget::new(512);
        assert_eq!(exhaust(&mut budget, start), 512);
        let later = start + Duration::from_millis(500);
        exhaust(&mut budget, later);

        assert!(
            !budget.take_rescan(start + Duration::from_millis(1001)),
            "a drop half a second in"
        );
        assert!(budget.take_rescan(later + Duration::from_millis(1001)));
    }

    #[test]
    fn a_lost_change_calls_for_one_rescan_once_quiet() {
        let start = Instant::now();
        let mut budget = EventBudget::new(512);

        budget.lose(start);

        assert!(!budget.take_rescan(start), "none at the loss");
        assert!(
            !budget.take_rescan(start + Duration::from_millis(999)),
            "none before a quiet second"
        );
        assert!(budget.take_rescan(start + Duration::from_secs(1)));
        assert!(
            !budget.take_rescan(start + Duration::from_secs(5)),
            "and only one"
        );
    }

    #[test]
    fn a_loss_during_the_quiet_second_delays_the_rescan() {
        let start = Instant::now();
        let mut budget = EventBudget::new(512);
        let later = start + Duration::from_millis(500);
        budget.lose(start);
        budget.lose(later);

        assert!(!budget.take_rescan(start + Duration::from_millis(1001)));
        assert!(budget.take_rescan(later + Duration::from_secs(1)));
        assert!(
            !budget.take_rescan(later + Duration::from_secs(5)),
            "two losses of one burst are one rescan"
        );
    }

    #[test]
    fn a_loss_takes_nothing_from_the_budget() {
        let start = Instant::now();
        let mut budget = EventBudget::new(2);
        for _ in 0..5 {
            budget.lose(start);
        }

        assert_eq!(exhaust(&mut budget, start), 2);
    }

    #[test]
    fn a_budget_of_zero_lets_nothing_through_and_each_refusal_calls_for_a_rescan() {
        let start = Instant::now();
        let mut budget = EventBudget::new(0);

        for seconds in [0, 2, 60, 3600] {
            let now = start + Duration::from_secs(seconds);
            assert!(!budget.admit(now), "an event {seconds} s in");
            assert!(
                budget.take_rescan(now + Duration::from_secs(1)),
                "the refusal {seconds} s in calls for a rescan"
            );
            assert!(!budget.take_rescan(now + Duration::from_secs(1)));
        }
    }
}
