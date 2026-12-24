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

//! The window's target: when a wanted size is handed out, the depth built for
//! it, and what it says of a frame it was not given. Without any adapter each
//! GPU test logs why and returns.

use super::refuse_registrations;
use crate::graphics::wgpu::system::resize_debounce::ResizeDebounce;
use crate::graphics::wgpu::system::swapchain_target::SwapchainTarget;
use crate::graphics::wgpu::tests::gpu::Gpu;
use khora_core::renderer::api::resource::{TextureId, TextureViewId};
use std::time::{Duration, Instant};

const CONFIGURED: (u32, u32) = (800, 600);
const A: (u32, u32) = (1200, 500);
const B: (u32, u32) = (640, 480);
/// The time between two frames, well under the debounce's quiet time.
const FRAME: Duration = Duration::from_millis(1);

/// A target whose surface has just been configured to `A`, and the instant it was.
fn just_configured_to_a() -> (SwapchainTarget, Instant) {
    let now = Instant::now();
    let mut target = SwapchainTarget::default();
    target.want(A);
    assert_eq!(target.settle(CONFIGURED, now), Some(A), "the setup");
    (target, now)
}

/// Returns the target's depth: its texture's id and its view's.
fn depth_of(gpu: &Gpu, target: &SwapchainTarget) -> (TextureId, TextureViewId) {
    let view = target.depth_view().expect("the target has a depth");
    let texture = gpu
        .device
        .get_wgpu_texture_view_entry(view)
        .expect("the device knows the depth's view")
        .source_texture_id
        .expect("the depth's view is one of a texture the device holds");
    (texture, view)
}

/// Asserts that `target` has a depth buffer of `size`, held by the device.
fn assert_depth_is(gpu: &Gpu, target: &SwapchainTarget, size: (u32, u32)) {
    let (texture, _) = depth_of(gpu, target);
    let texture = gpu
        .device
        .get_wgpu_texture(texture)
        .expect("the device holds the depth texture");
    assert_eq!((texture.width(), texture.height()), size);
    assert_eq!(texture.format(), wgpu::TextureFormat::Depth32Float);
}

// ─── The wanted size ────────────────────────────────────────────────────────

/// The wanted size is the last one recorded, before the surface follows it.
#[test]
fn the_wanted_size_is_the_last_one_recorded() {
    let mut target = SwapchainTarget::default();

    target.want(A);
    target.want(B);

    assert_eq!(target.wanted(), B);
    target.settle(CONFIGURED, Instant::now());
    assert_eq!(target.wanted(), B, "settling it leaves it wanted");
}

/// **A wanted size is handed out once.** The surface configured to it, nothing is left to do.
#[test]
fn a_wanted_size_settles_once() {
    let (mut target, now) = just_configured_to_a();

    for frame in 1..=ResizeDebounce::MAX_PENDING_POLLS + 1 {
        assert_eq!(target.settle(A, now + FRAME * frame), None, "frame {frame}");
    }
    assert_eq!(target.settle(A, now + ResizeDebounce::QUIET * 2), None);
}

/// A window that has the size its surface is configured to asks for nothing.
#[test]
fn the_configured_size_never_settles() {
    let now = Instant::now();
    let mut target = SwapchainTarget::default();
    target.want(CONFIGURED);

    assert_eq!(target.settle(CONFIGURED, now), None);
    assert_eq!(
        target.settle(CONFIGURED, now + ResizeDebounce::QUIET * 2),
        None
    );
}

/// **A size wanted just after a configure waits.** Kept from frame to frame, it settles.
#[test]
fn a_size_kept_from_frame_to_frame_settles() {
    let (mut target, now) = just_configured_to_a();
    target.want(B);

    for frame in 1..=ResizeDebounce::STABLE_REQUESTS {
        assert_eq!(target.settle(A, now + FRAME * frame), None, "frame {frame}");
    }

    let frame = ResizeDebounce::STABLE_REQUESTS + 1;
    assert_eq!(target.settle(A, now + FRAME * frame), Some(B));
}

/// A size settles by the frames it is kept for, not by how often the window reports it.
#[test]
fn a_size_reported_many_times_in_one_frame_still_waits() {
    let (mut target, now) = just_configured_to_a();

    for _ in 0..ResizeDebounce::STABLE_REQUESTS * 3 {
        target.want(B);
    }

    assert_eq!(target.settle(A, now + FRAME), None);
}

/// A window put back to the size its surface has gives up the size in between.
#[test]
fn a_size_given_up_before_it_settles_is_not_handed_out() {
    let (mut target, now) = just_configured_to_a();
    target.want(B);
    assert_eq!(target.settle(A, now + FRAME), None, "B waits");

    target.want(A);

    assert_eq!(target.settle(A, now + FRAME * 2), None);
    assert_eq!(target.settle(A, now + ResizeDebounce::QUIET * 2), None);
}

// ─── The depth ──────────────────────────────────────────────────────────────

/// The depth is built at the wanted size, whether the surface follows it yet or not.
#[test]
fn the_depth_is_built_at_the_wanted_size() {
    let Some(gpu) = Gpu::new("the_depth_is_built_at_the_wanted_size") else {
        return;
    };
    let mut target = SwapchainTarget::default();
    target.want((64, 32));
    assert_eq!(target.depth_view(), None, "wanting a size builds nothing");

    target.rebuild_depth(&gpu.device).expect("the depth builds");

    assert_depth_is(&gpu, &target, (64, 32));
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// **A rebuilt depth replaces the previous one**: the device forgets the texture and view it had.
#[test]
fn a_rebuilt_depth_destroys_the_previous_one() {
    let Some(gpu) = Gpu::new("a_rebuilt_depth_destroys_the_previous_one") else {
        return;
    };
    let mut target = SwapchainTarget::default();
    target.want((64, 32));
    target.rebuild_depth(&gpu.device).expect("the depth builds");
    let (old_texture, old_view) = depth_of(&gpu, &target);

    target.want((16, 48));
    target.rebuild_depth(&gpu.device).expect("it builds again");

    assert_depth_is(&gpu, &target, (16, 48));
    assert!(gpu.device.get_wgpu_texture(old_texture).is_none());
    assert!(gpu.device.get_wgpu_texture_view(&old_view).is_none());
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// **A zero size builds no depth and keeps the previous one**, a single zero side included.
#[test]
fn a_zero_size_builds_no_depth_and_keeps_the_previous_one() {
    let Some(gpu) = Gpu::new("a_zero_size_builds_no_depth_and_keeps_the_previous_one") else {
        return;
    };
    let mut target = SwapchainTarget::default();
    target
        .rebuild_depth(&gpu.device)
        .expect("nothing to do is no failure");
    assert_eq!(target.depth_view(), None, "no size was ever wanted");
    target.want((64, 32));
    target.rebuild_depth(&gpu.device).expect("the depth builds");
    let before = target.depth_view();

    for zero in [(0, 0), (0, 32), (64, 0)] {
        target.want(zero);
        target
            .rebuild_depth(&gpu.device)
            .expect("nothing to do is no failure");

        assert_eq!(target.depth_view(), before, "wanting {zero:?}");
        assert_depth_is(&gpu, &target, (64, 32));
    }
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A depth that cannot be rebuilt is none: never the id of the one given up.
#[test]
fn a_depth_that_cannot_be_rebuilt_is_none() {
    let Some(gpu) = Gpu::new("a_depth_that_cannot_be_rebuilt_is_none") else {
        return;
    };
    let mut target = SwapchainTarget::default();
    target.want((64, 32));
    target.rebuild_depth(&gpu.device).expect("the depth builds");

    refuse_registrations(&gpu);

    assert!(target.rebuild_depth(&gpu.device).is_err());
    assert_eq!(target.depth_view(), None);
}

// ─── The frame ──────────────────────────────────────────────────────────────

/// Without a frame held there is none to show nor to take.
#[test]
fn without_a_frame_there_is_none_to_take() {
    let mut target = SwapchainTarget::default();

    assert!(target.frame().is_none());
    assert!(target.take_frame().is_none());
}

/// **A released target leaves nothing on the device** and starts over.
#[test]
fn a_released_window_target_leaves_nothing_on_the_device() {
    let Some(gpu) = Gpu::new("a_released_window_target_leaves_nothing_on_the_device") else {
        return;
    };
    let mut target = SwapchainTarget::default();
    target.want((64, 32));
    target.rebuild_depth(&gpu.device).expect("the depth builds");
    let (texture, view) = depth_of(&gpu, &target);

    target.release(&gpu.device);

    assert!(gpu.device.get_wgpu_texture(texture).is_none());
    assert!(gpu.device.get_wgpu_texture_view(&view).is_none());
    assert_eq!(target.depth_view(), None);
    assert_eq!(target.wanted(), (0, 0));
}
