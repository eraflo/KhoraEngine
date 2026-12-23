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

//! The system-memory [`ResourceMonitor`], reading the tracking allocator's counters.

use std::borrow::Cow;

use khora_core::memory::memory_stats;
use khora_core::telemetry::monitoring::{
    MonitoredResourceType, ResourceMonitor, ResourceUsageReport,
};

/// A heap-memory monitor fed by the counters of `SaaTrackingAllocator`.
///
/// Without that allocator installed as the global one, every figure reads zero.
#[derive(Debug)]
pub struct MemoryMonitor {
    id: String,
}

impl MemoryMonitor {
    /// Creates a new memory monitor with the given identifier.
    pub fn new(id: String) -> Self {
        Self { id }
    }
}

impl ResourceMonitor for MemoryMonitor {
    fn monitor_id(&self) -> Cow<'static, str> {
        Cow::Owned(self.id.clone())
    }

    fn resource_type(&self) -> MonitoredResourceType {
        MonitoredResourceType::SystemRam
    }

    fn get_usage_report(&self) -> ResourceUsageReport {
        let stats = memory_stats();
        ResourceUsageReport {
            current_bytes: stats.current_allocated_bytes as u64,
            peak_bytes: Some(stats.peak_allocated_bytes),
            total_capacity_bytes: None, // System memory limit not easily available
        }
    }

    fn get_metrics(
        &self,
    ) -> Vec<(
        khora_core::telemetry::metrics::MetricId,
        khora_core::telemetry::metrics::MetricValue,
    )> {
        use khora_core::telemetry::metrics::{MetricId, MetricValue};
        let stats = memory_stats();
        // The DCC's heuristics read `memory.current_bytes` from its metric store
        // for pressure and allocation-churn signals.
        vec![
            (
                MetricId::new("memory", "current_bytes"),
                MetricValue::Gauge(stats.current_allocated_bytes as f64),
            ),
            (
                MetricId::new("memory", "peak_bytes"),
                MetricValue::Gauge(stats.peak_allocated_bytes as f64),
            ),
            (
                MetricId::new("memory", "bytes_allocated_lifetime"),
                MetricValue::Gauge(stats.bytes_allocated_lifetime as f64),
            ),
            (
                MetricId::new("memory", "net_allocations"),
                MetricValue::Gauge(stats.net_allocations() as f64),
            ),
        ]
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::Ordering;

    use khora_core::memory::{
        BYTES_ALLOCATED_LIFETIME, CURRENTLY_ALLOCATED_BYTES, PEAK_ALLOCATED_BYTES,
        TOTAL_ALLOCATIONS, TOTAL_DEALLOCATIONS,
    };
    use khora_core::telemetry::metrics::MetricValue;

    use super::*;

    #[test]
    fn memory_monitor_creation() {
        let monitor = MemoryMonitor::new("TestMemory".to_string());
        assert_eq!(monitor.monitor_id(), "TestMemory");
        assert_eq!(monitor.resource_type(), MonitoredResourceType::SystemRam);
    }

    #[test]
    fn memory_monitor_integration_test() {
        let monitor = MemoryMonitor::new("TestMemory".to_string());

        // Test monitor identification
        assert_eq!(monitor.monitor_id(), "TestMemory");
        assert_eq!(monitor.resource_type(), MonitoredResourceType::SystemRam);

        // Test memory tracking over time
        monitor.update();
        let updated_report = monitor.get_usage_report();
        assert!(updated_report.peak_bytes.is_some());
    }

    /// The monitor publishes the allocator's own counters, its peak included.
    ///
    /// The peak was reached before the monitor existed, and is reported still.
    /// The counters are process-wide: this test writes them, and relies on
    /// nextest running it in a process of its own.
    #[test]
    fn the_memory_monitor_publishes_the_allocators_counters() {
        CURRENTLY_ALLOCATED_BYTES.store(4096, Ordering::Relaxed);
        PEAK_ALLOCATED_BYTES.store(1 << 20, Ordering::Relaxed);
        TOTAL_ALLOCATIONS.store(10, Ordering::Relaxed);
        TOTAL_DEALLOCATIONS.store(7, Ordering::Relaxed);
        BYTES_ALLOCATED_LIFETIME.store(3 << 20, Ordering::Relaxed);

        let monitor = MemoryMonitor::new("Memory".to_owned());
        monitor.update();

        let published: BTreeMap<String, f64> = monitor
            .get_metrics()
            .into_iter()
            .map(|(id, value)| match value {
                MetricValue::Gauge(value) => (format!("{}.{}", id.namespace, id.name), value),
                other => panic!("`{}` is a gauge, not {other:?}", id.name),
            })
            .collect();
        assert_eq!(
            published,
            BTreeMap::from([
                (
                    "memory.bytes_allocated_lifetime".to_owned(),
                    f64::from(3 << 20)
                ),
                ("memory.current_bytes".to_owned(), 4096.0),
                ("memory.net_allocations".to_owned(), 3.0),
                ("memory.peak_bytes".to_owned(), f64::from(1 << 20)),
            ])
        );

        let report = monitor.get_usage_report();
        assert_eq!(report.current_bytes, 4096);
        assert_eq!(
            report.peak_bytes,
            Some(1 << 20),
            "the allocator's peak, not the most this monitor saw"
        );
    }
}
