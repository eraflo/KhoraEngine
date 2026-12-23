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

//! The render system: its thread contract, the size its viewport is asked for,
//! and its two targets, the window's and the viewport's.

use super::*;
use crate::graphics::wgpu::tests::gpu::Gpu;
use khora_core::renderer::traits::RenderSystem;

// winit makes a window off the main thread on Windows only.
#[cfg(windows)]
mod frames;
mod swapchain_target;
mod viewport_target;

fn assert_send_sync<T: Send + Sync>() {}

/// Makes every later registration on `gpu`'s device fail, by poisoning its registry's lock.
fn refuse_registrations(gpu: &Gpu) {
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        gpu.device
            .with_registry(|_| panic!("the registry's lock is poisoned for the test"))
    }));
    assert!(poisoned.is_err(), "the panic poisons the registry's lock");
}

/// **The render system is `Send + Sync` by its fields.**
///
/// The engine hands it across threads, and no `unsafe impl` vouches for
/// it: this compiles only while every field is `Send + Sync`.
#[test]
fn the_render_system_is_send_and_sync() {
    assert_send_sync::<WgpuRenderSystem>();
}

/// **A viewport size requested before the target exists builds nothing.**
///
/// The request changes nothing by itself, and there is nothing to rebuild at
/// the start of a frame.
#[test]
fn a_viewport_size_requested_before_the_target_exists_builds_nothing() {
    let mut system = WgpuRenderSystem::new();

    system.request_viewport_size(640, 480);
    system.settle_viewport_size();

    assert_eq!(system.viewport_size(), (0, 0));
    assert_eq!(system.viewport.settle(std::time::Instant::now()), None);
}

/// **A window larger than the device can render is wanted at its limit**, and a zero size is ignored.
#[test]
fn a_window_size_is_held_to_what_the_device_can_render() {
    let mut system = WgpuRenderSystem::new();
    let max = system.max_target_side();

    system.resize(u32::MAX, 480);
    assert_eq!(system.swapchain.wanted(), (max, 480));
    system.resize(640, max + 1);
    assert_eq!(system.swapchain.wanted(), (640, max));

    system.resize(0, 480);
    system.resize(320, 0);
    assert_eq!(system.swapchain.wanted(), (640, max));
}
