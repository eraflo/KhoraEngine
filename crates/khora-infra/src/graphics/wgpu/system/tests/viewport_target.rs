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

//! The editor viewport's target: built whole or not at all, rebuilt at the
//! size its panel settles on, and handed to egui once per rebuild. Without any
//! adapter each GPU test logs why and returns.

use super::refuse_registrations;
use crate::graphics::wgpu::system::resize_debounce::ResizeDebounce;
use crate::graphics::wgpu::system::viewport_target::{ViewportTarget, COLOR_FORMAT};
use crate::graphics::wgpu::tests::gpu::Gpu;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::renderer::RenderError;
use std::time::Instant;

const SMALL: (u32, u32) = (64, 32);
const LARGE: (u32, u32) = (128, 48);
const SHOWN: egui::TextureId = egui::TextureId::User(7);
const SHOWN_NEXT: egui::TextureId = egui::TextureId::User(8);

/// Returns a target built at `size`.
fn built(gpu: &Gpu, size: (u32, u32)) -> ViewportTarget {
    let mut target = ViewportTarget::default();
    target.build(&gpu.device, size).expect("the target builds");
    target
}

/// Returns the texture the target's colour view reads.
fn color_texture(target: &ViewportTarget) -> wgpu::Texture {
    let view = target.color_view().expect("the target is built");
    view.texture().clone()
}

/// Returns the texture `id` names a view of.
fn texture_named(gpu: &Gpu, id: TextureViewId) -> wgpu::Texture {
    let view = gpu
        .device
        .get_wgpu_texture_view(&id)
        .expect("the device knows the view");
    view.texture().clone()
}

/// Asserts that egui is handed `target`'s present colour view for `shown`.
fn assert_hands_over(target: &mut ViewportTarget, shown: egui::TextureId) {
    let present = color_texture(target);
    let (texture, view) = target.take_retarget().expect("a view to hand over");
    assert_eq!(texture, shown);
    assert_eq!(view.texture(), &present, "the view is the present target's");
}

/// Asserts that `target` has the size and the ids given, and a colour view.
fn assert_still(
    target: &ViewportTarget,
    size: (u32, u32),
    ids: Option<(TextureViewId, TextureViewId)>,
) {
    assert_eq!(target.size(), size);
    assert_eq!(target.view_ids(), ids);
    assert_eq!(color_texture(target).width(), size.0);
}

// ─── Before it is built ─────────────────────────────────────────────────────

/// **Before it is built the target is nothing**, and no size settles whatever is requested.
#[test]
fn before_it_is_built_the_target_is_nothing() {
    let now = Instant::now();
    let mut target = ViewportTarget::default();

    for frame in 0..=ResizeDebounce::MAX_PENDING_POLLS {
        let now = now + ResizeDebounce::QUIET * frame;
        target.request(LARGE, now);
        assert_eq!(target.settle(now), None, "frame {frame}");
    }

    assert_eq!(target.size(), (0, 0));
    assert_eq!(target.view_ids(), None);
    assert!(target.color_view().is_none());
    assert!(target.take_retarget().is_none());
}

/// A target that could not be built stays nothing.
#[test]
fn a_first_build_that_fails_leaves_nothing() {
    let Some(gpu) = Gpu::new("a_first_build_that_fails_leaves_nothing") else {
        return;
    };
    let mut target = ViewportTarget::default();
    refuse_registrations(&gpu);

    let refused = target.build(&gpu.device, SMALL);

    assert!(matches!(refused, Err(RenderError::Internal(_))));
    assert_eq!(target.size(), (0, 0));
    assert_eq!(target.view_ids(), None);
    assert!(target.color_view().is_none());
}

// ─── Built ──────────────────────────────────────────────────────────────────

/// **A built target has its size and two views the device knows**, a colour one and a depth one.
#[test]
fn a_built_target_has_its_size_and_two_views_the_device_knows() {
    let Some(gpu) = Gpu::new("a_built_target_has_its_size_and_two_views_the_device_knows") else {
        return;
    };

    let target = built(&gpu, SMALL);

    assert_eq!(target.size(), SMALL);
    let (color, depth) = target.view_ids().expect("the target is built");
    assert_ne!(color, depth);
    let color = texture_named(&gpu, color);
    let depth = texture_named(&gpu, depth);
    assert_eq!((color.width(), color.height()), SMALL);
    assert_eq!((depth.width(), depth.height()), SMALL);
    assert_eq!(color.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
    assert_eq!(COLOR_FORMAT, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(depth.format(), wgpu::TextureFormat::Depth32Float);
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// The colour view given to egui reads the texture the colour id is drawn into, and can be bound.
#[test]
fn the_colour_view_reads_the_texture_its_id_draws_into() {
    let Some(gpu) = Gpu::new("the_colour_view_reads_the_texture_its_id_draws_into") else {
        return;
    };

    let target = built(&gpu, SMALL);

    let (color, _) = target.view_ids().expect("the target is built");
    let texture = color_texture(&target);
    assert_eq!(texture, texture_named(&gpu, color));
    assert!(texture
        .usage()
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING));
}

/// **A rebuilt target has new views, and the device forgets the old ones.**
#[test]
fn a_rebuilt_target_unregisters_the_old_views() {
    let Some(gpu) = Gpu::new("a_rebuilt_target_unregisters_the_old_views") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    let (old_color, old_depth) = target.view_ids().expect("the target is built");

    target.build(&gpu.device, LARGE).expect("it builds again");

    assert_eq!(target.size(), LARGE);
    let (color, depth) = target.view_ids().expect("the target is built");
    for (id, name) in [(color, "colour"), (depth, "depth")] {
        let texture = texture_named(&gpu, id);
        assert_eq!((texture.width(), texture.height()), LARGE, "the {name}");
    }
    assert_eq!(color_texture(&target).width(), LARGE.0);
    assert!(gpu.device.get_wgpu_texture_view(&old_color).is_none());
    assert!(gpu.device.get_wgpu_texture_view(&old_depth).is_none());
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// **A rebuild that fails keeps the old target whole**, and gives egui nothing to change.
#[test]
fn a_rebuild_that_fails_keeps_the_old_target() {
    let Some(gpu) = Gpu::new("a_rebuild_that_fails_keeps_the_old_target") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);
    let ids = target.view_ids();
    refuse_registrations(&gpu);

    let refused = target.build(&gpu.device, LARGE);

    assert!(matches!(refused, Err(RenderError::Internal(_))));
    assert_still(&target, SMALL, ids);
    assert!(target.take_retarget().is_none());
}

// ─── The requested size ─────────────────────────────────────────────────────

/// **A requested size settles once**, and leaves the target as it is until it is rebuilt.
#[test]
fn a_requested_size_settles_once() {
    let Some(gpu) = Gpu::new("a_requested_size_settles_once") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    let ids = target.view_ids();
    let now = Instant::now();

    target.request(LARGE, now);

    assert_eq!(target.settle(now), Some(LARGE));
    assert_eq!(target.settle(now + ResizeDebounce::QUIET * 2), None);
    assert_still(&target, SMALL, ids);
}

/// Requesting the size the target has settles nothing.
#[test]
fn the_size_the_target_has_never_settles() {
    let Some(gpu) = Gpu::new("the_size_the_target_has_never_settles") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    let now = Instant::now();

    target.request(SMALL, now);

    assert_eq!(target.settle(now), None);
    assert_eq!(target.settle(now + ResizeDebounce::QUIET * 2), None);
}

/// A size asked for before the target exists settles once it does.
#[test]
fn a_size_requested_before_the_target_exists_settles_once_it_does() {
    let Some(gpu) = Gpu::new("a_size_requested_before_the_target_exists_settles_once_it_does")
    else {
        return;
    };
    let now = Instant::now();
    let mut target = ViewportTarget::default();
    target.request(LARGE, now);
    assert_eq!(target.settle(now), None, "there is no target to rebuild");

    target.build(&gpu.device, SMALL).expect("the target builds");

    assert_eq!(target.settle(now), Some(LARGE));
}

// ─── What egui shows ────────────────────────────────────────────────────────

/// **egui is given the new view once per rebuild**, and nothing for the target it was bound to.
#[test]
fn egui_is_given_the_new_view_once_per_rebuild() {
    let Some(gpu) = Gpu::new("egui_is_given_the_new_view_once_per_rebuild") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);
    assert!(target.take_retarget().is_none(), "egui shows it as built");

    for size in [LARGE, SMALL] {
        target.build(&gpu.device, size).expect("it builds again");

        assert_hands_over(&mut target, SHOWN);
        assert!(target.take_retarget().is_none(), "handed over once");
    }
}

/// Two rebuilds with no hand-over between them give egui the last view, once.
#[test]
fn two_rebuilds_in_a_row_hand_over_the_last_view_once() {
    let Some(gpu) = Gpu::new("two_rebuilds_in_a_row_hand_over_the_last_view_once") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);

    target.build(&gpu.device, LARGE).expect("it builds again");
    target.build(&gpu.device, SMALL).expect("and once more");

    assert_hands_over(&mut target, SHOWN);
    assert!(target.take_retarget().is_none());
}

/// **A hand-over that failed is made again**, once.
#[test]
fn a_failed_hand_over_is_made_again() {
    let Some(gpu) = Gpu::new("a_failed_hand_over_is_made_again") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);
    target.build(&gpu.device, LARGE).expect("it builds again");
    assert_hands_over(&mut target, SHOWN);

    target.retarget_failed();

    assert_hands_over(&mut target, SHOWN);
    assert!(target.take_retarget().is_none());
}

/// A target egui does not show is never handed over, not even once it is bound.
#[test]
fn a_target_egui_does_not_show_is_never_handed_over() {
    let Some(gpu) = Gpu::new("a_target_egui_does_not_show_is_never_handed_over") else {
        return;
    };
    let mut target = built(&gpu, SMALL);

    target.build(&gpu.device, LARGE).expect("it builds again");
    assert!(target.take_retarget().is_none(), "rebuilt");
    target.retarget_failed();
    assert!(target.take_retarget().is_none(), "nothing was handed over");

    target.show_in(SHOWN);
    assert!(target.take_retarget().is_none(), "egui shows it as built");
}

/// **Binding the target again makes nothing stale**; the next rebuild goes to the new texture.
#[test]
fn binding_again_makes_nothing_stale() {
    let Some(gpu) = Gpu::new("binding_again_makes_nothing_stale") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);
    target.build(&gpu.device, LARGE).expect("it builds again");

    target.show_in(SHOWN_NEXT);
    assert!(target.take_retarget().is_none());

    target.build(&gpu.device, SMALL).expect("and once more");
    assert_hands_over(&mut target, SHOWN_NEXT);
}

/// **A released target leaves nothing on the device**, and egui is handed nothing of it.
#[test]
fn a_released_viewport_target_leaves_nothing_on_the_device() {
    let Some(gpu) = Gpu::new("a_released_viewport_target_leaves_nothing_on_the_device") else {
        return;
    };
    let mut target = built(&gpu, SMALL);
    target.show_in(SHOWN);
    target.build(&gpu.device, LARGE).expect("the target builds");
    let (color, depth) = target.view_ids().expect("the target is built");

    target.release(&gpu.device);

    assert!(gpu.device.get_wgpu_texture_view(&color).is_none());
    assert!(gpu.device.get_wgpu_texture_view(&depth).is_none());
    assert_eq!(target.size(), (0, 0));
    assert_eq!(target.view_ids(), None);
    assert!(target.take_retarget().is_none());
}
