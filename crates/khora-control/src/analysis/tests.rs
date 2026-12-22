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

use super::*;
use crate::metrics::MetricStore;
use std::time::Duration;

fn default_context() -> DccContext {
    DccContext::default()
}

fn simulation_context() -> DccContext {
    DccContext::default()
}

/// A context aiming for frames of `ms` milliseconds.
fn aiming_for(ms: f64) -> DccContext {
    DccContext {
        setpoint: Duration::from_secs_f64(ms / 1_000.0),
        ..DccContext::default()
    }
}

// ── Phase Heuristics ─────────────────────────────────────────────

#[test]
fn test_normal_simulation_no_negotiation() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(!report.needs_negotiation);
    assert!((report.suggested_latency_ms - 16.66).abs() < 0.1);
    assert!(!report.death_spiral_detected);
}

#[test]
fn test_default_latency_target() {
    let engine = HeuristicEngine;
    let ctx = default_context();
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!((report.suggested_latency_ms - 16.66).abs() < 0.1);
}

// ── Thermal Heuristics ───────────────────────────────────────────

#[test]
fn test_thermal_throttling_triggers_negotiation() {
    let engine = HeuristicEngine;
    let mut ctx = aiming_for(1_000.0 / 30.0);
    ctx.hardware.thermal = ThermalStatus::Throttling;
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.suggested_latency_ms >= 33.33);
}

#[test]
fn test_thermal_critical_emergency() {
    let engine = HeuristicEngine;
    let mut ctx = aiming_for(50.0);
    ctx.hardware.thermal = ThermalStatus::Critical;
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.suggested_latency_ms >= 50.0);
}

// ── Battery Heuristics ───────────────────────────────────────────

#[test]
fn test_battery_low_caps_fps() {
    let engine = HeuristicEngine;
    let mut ctx = aiming_for(1_000.0 / 30.0);
    ctx.hardware.battery = BatteryLevel::Low;
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.suggested_latency_ms >= 33.33);
}

#[test]
fn test_battery_critical_aggressive_cap() {
    let engine = HeuristicEngine;
    let mut ctx = aiming_for(50.0);
    ctx.hardware.battery = BatteryLevel::Critical;
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.suggested_latency_ms >= 50.0);
}

/// **An alert on heat or battery names the rate in force.** Aiming for 40 ms,
/// two periods of a 50 Hz display, both say 25 frames a second, not 30.
#[test]
fn heat_and_battery_alerts_name_the_rate_in_force() {
    let mut ctx = aiming_for(40.0);
    ctx.hardware.thermal = ThermalStatus::Throttling;
    ctx.hardware.battery = BatteryLevel::Low;

    let report = HeuristicEngine.analyze(&ctx, &MetricStore::new());

    for source in ["Thermal", "Battery"] {
        let alert = (report.alerts.iter())
            .find(|alert| alert.starts_with(source))
            .unwrap_or_else(|| panic!("no {source} alert: {:?}", report.alerts));
        assert!(alert.contains("25") && !alert.contains("30"), "{alert}");
    }
}

// ── Frame Time Heuristics ────────────────────────────────────────

#[test]
fn test_high_frame_time_triggers_negotiation() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let mut store = MetricStore::new();

    let id = MetricId::new("frame", "critical_ms");
    for _ in 0..20 {
        store.push(id.clone(), 22.0); // 22ms > 18ms warn threshold
    }

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
}

#[test]
fn test_critical_frame_time_pressure() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let mut store = MetricStore::new();

    let id = MetricId::new("frame", "critical_ms");
    for _ in 0..20 {
        store.push(id.clone(), 30.0); // 30ms > 25ms critical threshold
    }

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(!report.alerts.is_empty());
}

/// **Ten frames over the critical threshold raise a critical alert.**
///
/// The heuristics read the frame's critical path, `frame:critical_ms`: ten
/// samples at 30 ms, over the 25 ms threshold, ask for a negotiation and say
/// why.
#[test]
fn ten_critical_path_samples_over_the_threshold_raise_a_critical_alert() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let mut store = MetricStore::new();

    let id = MetricId::new("frame", "critical_ms");
    for _ in 0..10 {
        store.push(id.clone(), 30.0);
    }

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(
        report.alerts.iter().any(|a| a.contains("CRITICAL")),
        "{:?}",
        report.alerts
    );
}

/// **The renderer's frame-time metric does not reach the heuristics.**
///
/// The same ten samples at 30 ms, on `renderer:frame_time`, ask for nothing:
/// the frame's time comes from its report, not from that metric.
#[test]
fn the_renderer_frame_time_metric_raises_nothing() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let mut store = MetricStore::new();

    let id = MetricId::new("renderer", "frame_time");
    for _ in 0..10 {
        store.push(id.clone(), 30.0);
    }

    let report = engine.analyze(&ctx, &store);
    assert!(!report.needs_negotiation);
    assert!(report.alerts.is_empty(), "{:?}", report.alerts);
}

/// Frames of `critical_ms`, one after the other, as the DCC files their reports.
fn critical_frames(critical_ms: impl IntoIterator<Item = f32>) -> MetricStore {
    let mut store = MetricStore::new();
    for ms in critical_ms {
        store.push(MetricId::new("frame", "critical_ms"), ms);
    }
    store
}

/// **The frame-time heuristics follow the setpoint.**
///
/// Frames of 30 ms are on time at 33.33 ms and ask for nothing; at 6.94 ms they
/// are over half as long again as the setpoint, and critical.
#[test]
fn frame_time_heuristics_follow_the_setpoint() {
    let store = critical_frames([30.0; 20]);

    let relaxed = HeuristicEngine.analyze(&aiming_for(1_000.0 / 30.0), &store);
    assert!(
        !relaxed.needs_negotiation && relaxed.alerts.is_empty(),
        "30 ms is on time at 33.33 ms: {:?}",
        relaxed.alerts
    );

    let fast = HeuristicEngine.analyze(&aiming_for(1_000.0 / 144.0), &store);
    assert!((fast.suggested_latency_ms - 6.944).abs() < 0.01);
    assert!(fast.needs_negotiation);
    assert!(
        fast.alerts.iter().any(|alert| alert.contains("CRITICAL")),
        "30 ms is critical at 6.94 ms: {:?}",
        fast.alerts
    );
}

/// **What counts as a long frame, a stutter or a rise is a share of the setpoint.**
///
/// At 33.33 ms a frame is long over 36 ms, frames stutter past 4 ms of standard
/// deviation and rise past 4 ms a window: 35 ms frames, frames varying by 3 ms
/// and frames rising by 3 ms raise nothing. At 6.94 ms the shares are 7.5, 0.83
/// and 0.83 ms: 8 ms frames, frames varying by 1 ms and frames rising by 1 ms
/// each ask for a negotiation.
#[test]
fn long_frames_stutter_and_trend_are_shares_of_the_setpoint() {
    let varying = |around: f32, by: f32| {
        critical_frames((0..20).map(move |i| if i % 2 == 0 { around - by } else { around + by }))
    };
    let rising = |from: f32, by: f32| {
        critical_frames((0..20).map(move |i| if i < 10 { from } else { from + by }))
    };

    let relaxed = aiming_for(1_000.0 / 30.0);
    for (what, store) in [
        ("long", critical_frames([35.0; 20])),
        ("varying", varying(30.0, 3.0)),
        ("rising", rising(28.0, 3.0)),
    ] {
        let report = HeuristicEngine.analyze(&relaxed, &store);
        assert!(report.alerts.is_empty(), "{what}: {:?}", report.alerts);
    }

    let fast = aiming_for(1_000.0 / 144.0);
    for (alert, store) in [
        ("FrameTime", critical_frames([8.0; 20])),
        ("Variance", varying(6.0, 1.0)),
        ("Trend", rising(5.5, 1.0)),
    ] {
        let report = HeuristicEngine.analyze(&fast, &store);
        assert!(report.needs_negotiation, "{alert}");
        assert!(
            report.alerts.iter().any(|raised| raised.contains(alert)),
            "{alert}: {:?}",
            report.alerts
        );
    }
}

// ── Stutter Detection ────────────────────────────────────────────

#[test]
fn test_high_variance_stutter_detection() {
    let engine = HeuristicEngine;
    let ctx = simulation_context();
    let mut store = MetricStore::new();

    let id = MetricId::new("frame", "critical_ms");
    // Alternating between 5ms and 30ms = extreme stutter
    for i in 0..20 {
        store.push(id.clone(), if i % 2 == 0 { 5.0 } else { 30.0 });
    }

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.alerts.iter().any(|a| a.contains("Variance")));
}

// ── GPU Pressure ─────────────────────────────────────────────────

#[test]
fn test_gpu_pressure_triggers_negotiation() {
    let engine = HeuristicEngine;
    let mut ctx = simulation_context();
    ctx.hardware.gpu_load = Some(0.96);
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.alerts.iter().any(|a| a.contains("GPU")));
}

/// **An unknown GPU load raises nothing, and counts as no pressure.**
///
/// Critical heat and a saturated processor are two pressures; a GPU whose
/// load nobody measured is not a third, so no death spiral.
#[test]
fn an_unknown_gpu_load_raises_nothing() {
    let engine = HeuristicEngine;
    let mut ctx = simulation_context();
    ctx.hardware.thermal = ThermalStatus::Critical;
    ctx.hardware.cpu_load = 0.98;
    ctx.hardware.gpu_load = None;
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(!report.alerts.iter().any(|a| a.contains("GPU")));
    assert!(!report.death_spiral_detected, "two pressures, not three");
}

/// `count` frames that kept the GPU busy `gpu_ms` each, as the DCC files
/// their frame reports.
fn gpu_frames(count: usize, gpu_ms: f32) -> MetricStore {
    let mut store = MetricStore::new();
    for _ in 0..count {
        store.push(MetricId::new("frame", "gpu_ms"), gpu_ms);
    }
    store
}

/// **The GPU load is the frames' GPU time over the frame time aimed for.**
///
/// 16 ms of GPU work against a 16.67 ms setpoint is a load of 0.96; the same
/// work against 33.33 ms is 0.48.
#[test]
fn the_gpu_load_is_the_frames_gpu_time_over_the_setpoint() {
    let store = gpu_frames(10, 16.0);
    let period = Duration::from_secs_f64(1.0 / 60.0);

    let full = gpu_load(&store, period).expect("the frames were timed on the GPU");
    let relaxed = gpu_load(&store, 2 * period).expect("the frames were timed on the GPU");

    assert!((full - 16.0 / 16.66).abs() < 0.01, "{full}");
    assert!((relaxed - 16.0 / 33.33).abs() < 0.01, "{relaxed}");
}

/// **A GPU over the frame time aimed for is loaded fully, not more.**
#[test]
fn a_gpu_over_the_setpoint_is_loaded_fully() {
    let store = gpu_frames(10, 40.0);

    assert_eq!(gpu_load(&store, Duration::from_millis(16)), Some(1.0));
}

/// **No frame timed on the GPU leaves its load unknown, not idle.**
#[test]
fn no_frame_timed_on_the_gpu_leaves_its_load_unknown() {
    assert_eq!(
        gpu_load(&MetricStore::new(), Duration::from_millis(16)),
        None
    );
}

// ── Memory Heuristics ────────────────────────────────────────────

#[test]
fn test_memory_pressure_triggers_negotiation() {
    let engine = HeuristicEngine;
    let mut ctx = simulation_context();
    ctx.memory_pressure = 0.96; // above critical
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.needs_negotiation);
    assert!(report.alerts.iter().any(|a| a.contains("Memory")));
}

#[test]
fn test_no_memory_pressure_no_alert() {
    let engine = HeuristicEngine;
    let ctx = simulation_context(); // memory_pressure defaults to 0.0
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(!report.alerts.iter().any(|a| a.contains("Memory")));
}

// ── Death Spiral ─────────────────────────────────────────────────

#[test]
fn test_death_spiral_detection() {
    let engine = HeuristicEngine;
    let mut ctx = simulation_context();
    ctx.hardware.thermal = ThermalStatus::Critical; // +1 pressure
    ctx.hardware.cpu_load = 0.98; // +1 pressure
    ctx.hardware.gpu_load = Some(0.97); // +1 pressure
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(report.death_spiral_detected);
    assert!(report.needs_negotiation);
    assert!(report.alerts.iter().any(|a| a.contains("DEATH SPIRAL")));
}

#[test]
fn test_no_death_spiral_with_single_pressure() {
    let engine = HeuristicEngine;
    let mut ctx = simulation_context();
    ctx.hardware.thermal = ThermalStatus::Throttling; // Only 1 pressure
    let store = MetricStore::new();

    let report = engine.analyze(&ctx, &store);
    assert!(!report.death_spiral_detected);
}
