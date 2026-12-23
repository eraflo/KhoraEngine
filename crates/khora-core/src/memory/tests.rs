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

//! What the allocator's counters read as.

use super::*;

/// Net allocations are the allocations less the deallocations.
///
/// Negative when more releases were counted: a block allocated before the
/// counting began is released after it.
#[test]
fn net_allocations_is_allocations_less_deallocations() {
    for (allocations, deallocations, net) in [(0, 0, 0), (10, 3, 7), (4, 4, 0), (3, 5, -2)] {
        let stats = MemoryStats {
            total_allocations: allocations,
            total_deallocations: deallocations,
            ..MemoryStats::default()
        };
        assert_eq!(
            stats.net_allocations(),
            net,
            "{allocations} allocated, {deallocations} released"
        );
    }
}

/// Each figure of the stats is its own counter's.
///
/// The counters are process-wide: this binary installs no tracking allocator,
/// and no other test of it writes them.
#[test]
fn memory_stats_reads_each_counter() {
    CURRENTLY_ALLOCATED_BYTES.store(11, Ordering::Relaxed);
    PEAK_ALLOCATED_BYTES.store(22, Ordering::Relaxed);
    TOTAL_ALLOCATIONS.store(33, Ordering::Relaxed);
    TOTAL_DEALLOCATIONS.store(44, Ordering::Relaxed);
    BYTES_ALLOCATED_LIFETIME.store(55, Ordering::Relaxed);

    assert_eq!(
        memory_stats(),
        MemoryStats {
            current_allocated_bytes: 11,
            peak_allocated_bytes: 22,
            total_allocations: 33,
            total_deallocations: 44,
            bytes_allocated_lifetime: 55,
        }
    );
}
