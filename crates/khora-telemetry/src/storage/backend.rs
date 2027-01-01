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

//! Storage backends for telemetry data.

use khora_core::telemetry::{
    metrics::MetricType, Metric, MetricId, MetricValue, MetricsError, MetricsResult,
};
use std::fmt::Debug;

pub use super::backend_stats::BackendStats;

/// The samples a histogram keeps, the last ones; its buckets count them all.
pub const HISTOGRAM_SAMPLES: usize = 256;

/// Trait defining the interface for metrics storage backends
pub trait MetricsBackend: Send + Sync + Debug + 'static {
    /// Returns a reference to this object as Any for downcasting
    fn as_any(&self) -> &dyn std::any::Any;
    /// Stores or updates a metric
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::StorageError`] when the storage cannot be written.
    fn put_metric(&self, metric: Metric) -> MetricsResult<()>;

    /// Returns a metric by ID
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::MetricNotFound`] when no metric has `id`, or
    /// [`MetricsError::StorageError`] when the storage cannot be read.
    fn get_metric(&self, id: &MetricId) -> MetricsResult<Metric>;

    /// Changes the value of a metric in place, no other write in between, and stamps it
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::MetricNotFound`] when no metric has `id`,
    /// [`MetricsError::StorageError`] when the storage cannot be written, or
    /// `change`'s error.
    fn update_metric(
        &self,
        id: &MetricId,
        change: &mut dyn FnMut(&mut MetricValue) -> MetricsResult<()>,
    ) -> MetricsResult<()>;

    /// Returns whether a metric exists
    fn contains_metric(&self, id: &MetricId) -> bool;

    /// Removes a metric
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::MetricNotFound`] when no metric has `id`, or
    /// [`MetricsError::StorageError`] when the storage cannot be written.
    fn remove_metric(&self, id: &MetricId) -> MetricsResult<()>;

    /// Returns all metric IDs currently stored
    fn list_metric_ids(&self) -> Vec<MetricId>;

    /// Returns all metrics (potentially expensive operation)
    fn list_all_metrics(&self) -> Vec<Metric>;

    /// Clears all metrics
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::StorageError`] when the storage cannot be written.
    fn clear_all(&self) -> MetricsResult<()>;

    /// Returns the number of metrics stored
    fn metric_count(&self) -> usize;

    // Convenience methods for common operations

    /// Increments a counter by the given amount
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::TypeMismatch`] when the metric is not a counter,
    /// or what [`update_metric`](Self::update_metric) returns on failure.
    fn increment_counter(&self, id: &MetricId, delta: u64) -> MetricsResult<u64> {
        let mut total = 0;
        self.update_metric(id, &mut |value| match value {
            MetricValue::Counter(count) => {
                *count = count.saturating_add(delta);
                total = *count;
                Ok(())
            }
            other => Err(mismatch(MetricType::Counter, other)),
        })?;
        Ok(total)
    }

    /// Sets a gauge's value
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::TypeMismatch`] when the metric is not a gauge,
    /// or what [`update_metric`](Self::update_metric) returns on failure.
    fn set_gauge(&self, id: &MetricId, value: f64) -> MetricsResult<()> {
        self.update_metric(id, &mut |held| match held {
            MetricValue::Gauge(gauge) => {
                *gauge = value;
                Ok(())
            }
            other => Err(mismatch(MetricType::Gauge, other)),
        })
    }

    /// Adds `delta` to a gauge, and returns its new value
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::TypeMismatch`] when the metric is not a gauge,
    /// or what [`update_metric`](Self::update_metric) returns on failure.
    fn add_to_gauge(&self, id: &MetricId, delta: f64) -> MetricsResult<f64> {
        let mut total = 0.0;
        self.update_metric(id, &mut |held| match held {
            MetricValue::Gauge(gauge) => {
                *gauge += delta;
                total = *gauge;
                Ok(())
            }
            other => Err(mismatch(MetricType::Gauge, other)),
        })?;
        Ok(total)
    }

    /// Adds a sample to a histogram
    ///
    /// The buckets count every sample; the samples themselves are the last
    /// [`HISTOGRAM_SAMPLES`].
    ///
    /// # Errors
    ///
    /// Returns [`MetricsError::TypeMismatch`] when the metric is not a histogram,
    /// or what [`update_metric`](Self::update_metric) returns on failure.
    fn record_histogram_sample(&self, id: &MetricId, sample: f64) -> MetricsResult<()> {
        self.update_metric(id, &mut |held| match held {
            MetricValue::Histogram {
                samples,
                bucket_bounds,
                bucket_counts,
            } => {
                if samples.len() == HISTOGRAM_SAMPLES {
                    samples.remove(0);
                }
                samples.push(sample);
                for (bound, count) in bucket_bounds.iter().zip(bucket_counts) {
                    if sample <= *bound {
                        *count += 1;
                    }
                }
                Ok(())
            }
            other => Err(mismatch(MetricType::Histogram, other)),
        })
    }
}

/// Returns the refusal of an operation on a metric holding `found`.
fn mismatch(expected: MetricType, found: &MetricValue) -> MetricsError {
    MetricsError::TypeMismatch {
        expected,
        found: found.metric_type(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::telemetry::metrics::{Metric, MetricId};

    // Mock backend for testing
    #[derive(Debug)]
    struct MockBackend;

    impl MetricsBackend for MockBackend {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn put_metric(&self, _metric: Metric) -> MetricsResult<()> {
            Ok(())
        }

        fn get_metric(&self, id: &MetricId) -> MetricsResult<Metric> {
            Err(MetricsError::MetricNotFound(id.clone()))
        }

        fn update_metric(
            &self,
            id: &MetricId,
            _change: &mut dyn FnMut(&mut MetricValue) -> MetricsResult<()>,
        ) -> MetricsResult<()> {
            Err(MetricsError::MetricNotFound(id.clone()))
        }

        fn contains_metric(&self, _id: &MetricId) -> bool {
            false
        }

        fn remove_metric(&self, id: &MetricId) -> MetricsResult<()> {
            Err(MetricsError::MetricNotFound(id.clone()))
        }

        fn list_metric_ids(&self) -> Vec<MetricId> {
            Vec::new()
        }

        fn list_all_metrics(&self) -> Vec<Metric> {
            Vec::new()
        }

        fn clear_all(&self) -> MetricsResult<()> {
            Ok(())
        }

        fn metric_count(&self) -> usize {
            0
        }
    }

    #[test]
    fn test_backend_trait_compilation() {
        let backend = MockBackend;
        assert_eq!(backend.metric_count(), 0);
        assert!(!backend.contains_metric(&MetricId::new("test", "metric")));
    }
}
