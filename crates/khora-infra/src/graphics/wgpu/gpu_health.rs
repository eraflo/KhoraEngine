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

//! The `GpuHealth` flags: whether a GPU device was lost, ran out of memory or refused a command.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Shared, lock-free health flags for a GPU device.
///
/// Raised by the device's error callbacks, read by the render system before it
/// submits. Sticky: the device cannot recover a loss in place, and an image
/// drawn before a refusal may miss what was refused.
/// See the book: concepts/rendering.md, "Device-loss resilience".
#[derive(Debug, Default)]
pub(crate) struct GpuHealth {
    /// Set when the device was reported lost (driver crash/reset/destroy) or an
    /// internal device error was observed.
    device_lost: AtomicBool,
    /// Set when the device/surface reported an out-of-memory condition.
    out_of_memory: AtomicBool,
    /// What the device said of the first command it refused.
    refused: OnceLock<String>,
}

impl GpuHealth {
    /// Marks the device as lost. Idempotent and callable from the wgpu
    /// callback thread.
    pub(crate) fn mark_device_lost(&self) {
        self.device_lost.store(true, Ordering::SeqCst);
    }

    /// Marks the device as out-of-memory. Idempotent and callable from the
    /// wgpu callback thread.
    pub(crate) fn mark_out_of_memory(&self) {
        self.out_of_memory.store(true, Ordering::SeqCst);
    }

    /// Records that the device refused a command, and why; only the first is kept.
    pub(crate) fn mark_refused(&self, why: String) {
        // Set already: an earlier refusal is the one that tells the cause.
        let _ = self.refused.set(why);
    }

    /// Returns why the device refused a command, the first it refused.
    pub(crate) fn refused(&self) -> Option<&str> {
        self.refused.get().map(String::as_str)
    }

    /// Returns whether the device has been reported lost.
    pub(crate) fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::SeqCst)
    }

    /// Returns whether the device has reported an out-of-memory condition.
    pub(crate) fn is_out_of_memory(&self) -> bool {
        self.out_of_memory.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_health_starts_clean() {
        let health = GpuHealth::default();
        assert!(!health.is_device_lost());
        assert!(!health.is_out_of_memory());
    }

    #[test]
    fn gpu_health_device_lost_is_sticky() {
        let health = GpuHealth::default();
        health.mark_device_lost();
        assert!(health.is_device_lost());
        // Sticky: a second read still reports lost.
        assert!(health.is_device_lost());
    }

    #[test]
    fn gpu_health_out_of_memory_independent_of_lost() {
        let health = GpuHealth::default();
        health.mark_out_of_memory();
        assert!(health.is_out_of_memory());
        assert!(!health.is_device_lost());
    }
}
