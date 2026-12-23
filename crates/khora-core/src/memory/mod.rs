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

//! Provides a public interface for querying engine-wide memory allocation statistics.
//!
//! This module defines a set of global atomic counters for detailed memory tracking.
//! It forms a "contract" where a registered global allocator is responsible for
//! incrementing these counters, and any part of the engine can read them in a
//! thread-safe manner to monitor memory usage.
//!
//! The primary use case is for the `khora-telemetry` crate to collect these stats
//! and feed them into the Dynamic Context Core (DCC) for adaptive decision-making.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

// --- Global Memory Counters ---

/// Tracks the total number of bytes currently allocated by the registered global allocator.
pub static CURRENTLY_ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Tracks the peak number of bytes ever allocated simultaneously during the application's lifetime.
pub static PEAK_ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);

/// Tracks the total number of allocation calls made.
pub static TOTAL_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

/// Tracks the total number of deallocation calls made.
pub static TOTAL_DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);

/// Tracks the cumulative total of bytes ever allocated over the application's lifetime.
pub static BYTES_ALLOCATED_LIFETIME: AtomicU64 = AtomicU64::new(0);

/// What the tracking allocator has counted since the process started.
///
/// Every figure is zero while no tracking allocator is installed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryStats {
    /// The bytes in use.
    pub current_allocated_bytes: usize,
    /// The most bytes ever in use at once.
    pub peak_allocated_bytes: u64,
    /// The number of blocks allocated.
    pub total_allocations: u64,
    /// The number of blocks released.
    pub total_deallocations: u64,
    /// The sum of all bytes ever allocated, a block's growth included.
    pub bytes_allocated_lifetime: u64,
}

impl MemoryStats {
    /// Returns the blocks allocated less those released; negative when more
    /// releases than allocations were counted.
    pub fn net_allocations(&self) -> i64 {
        self.total_allocations as i64 - self.total_deallocations as i64
    }
}

/// Returns what the tracking allocator's counters hold.
pub fn memory_stats() -> MemoryStats {
    MemoryStats {
        current_allocated_bytes: CURRENTLY_ALLOCATED_BYTES.load(Ordering::Relaxed),
        peak_allocated_bytes: PEAK_ALLOCATED_BYTES.load(Ordering::Relaxed),
        total_allocations: TOTAL_ALLOCATIONS.load(Ordering::Relaxed),
        total_deallocations: TOTAL_DEALLOCATIONS.load(Ordering::Relaxed),
        bytes_allocated_lifetime: BYTES_ALLOCATED_LIFETIME.load(Ordering::Relaxed),
    }
}

#[cfg(test)]
mod tests;
