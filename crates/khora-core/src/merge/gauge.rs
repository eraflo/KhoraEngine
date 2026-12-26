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

//! [`Gauge`], an amount out of a maximum.

use serde::{Deserialize, Serialize};

/// An amount out of a maximum: health, fuel, stamina.
///
/// A merge keeps what is missing: 130 of damage stay 130 when the maximum rises.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename = "khora.Gauge")]
pub struct Gauge {
    /// The amount left, between 0 and [`max`](Self::max).
    pub current: f32,
    /// The amount when full.
    pub max: f32,
}

impl Gauge {
    /// Creates a gauge filled to `max`.
    pub fn full(max: f32) -> Self {
        Self { current: max, max }
    }

    /// Returns what is missing to be full.
    pub fn missing(&self) -> f32 {
        self.max - self.current
    }

    /// Lowers the amount by `by`, held between 0 and the maximum.
    pub fn lower(&mut self, by: f32) {
        self.hold(self.current - by);
    }

    /// Raises the amount by `by`, held between 0 and the maximum.
    pub fn raise(&mut self, by: f32) {
        self.hold(self.current + by);
    }

    /// Sets the amount to `current`, held between 0 and the maximum; not a number changes nothing.
    fn hold(&mut self, current: f32) {
        if current.is_nan() {
            return;
        }
        // Not `clamp`, which panics when the maximum is below 0.
        self.current = current.min(self.max).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::Gauge;

    #[test]
    fn a_full_gauge_misses_nothing() {
        let gauge = Gauge::full(250.0);
        assert_eq!(
            gauge,
            Gauge {
                current: 250.0,
                max: 250.0
            }
        );
        assert_eq!(gauge.missing(), 0.0);
    }

    #[test]
    fn a_gauge_misses_what_was_taken_from_it() {
        let mut gauge = Gauge::full(250.0);
        gauge.lower(130.0);
        assert_eq!(gauge.current, 120.0);
        assert_eq!(gauge.missing(), 130.0);
        gauge.raise(30.0);
        assert_eq!(gauge.current, 150.0);
        assert_eq!(gauge.missing(), 100.0);
        assert_eq!(gauge.max, 250.0, "the maximum never moves");
    }

    #[test]
    fn a_gauge_is_held_to_its_ends() {
        let mut gauge = Gauge::full(10.0);
        gauge.lower(25.0);
        assert_eq!(gauge.current, 0.0);
        gauge.raise(25.0);
        assert_eq!(gauge.current, 10.0);
        gauge.lower(f32::INFINITY);
        assert_eq!(gauge.current, 0.0);
        gauge.raise(f32::INFINITY);
        assert_eq!(gauge.current, 10.0);
    }

    /// A negative amount goes the other way, and stops at the same ends.
    #[test]
    fn a_negative_amount_never_passes_an_end() {
        let mut gauge = Gauge::full(10.0);
        gauge.lower(-5.0);
        assert_eq!(gauge.current, 10.0);
        gauge.lower(8.0);
        gauge.raise(-5.0);
        assert_eq!(gauge.current, 0.0);
    }

    /// A maximum an author typed below 0 leaves no room: the gauge is empty, never a panic.
    #[test]
    fn a_gauge_with_a_negative_maximum_is_empty() {
        let mut gauge = Gauge {
            current: 0.0,
            max: -5.0,
        };
        gauge.raise(3.0);
        assert_eq!(gauge.current, 0.0);
        gauge.lower(3.0);
        assert_eq!(gauge.current, 0.0);
    }
}
