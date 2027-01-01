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

//! The render family's menu, and its place after the shadows.

use khora_core::agent::gorna::StrategyId::{self, Balanced, HighPerformance, LowPower};
use khora_core::agent::registration::{check_registrations, BootError};
use khora_core::agent::{Agent, ExecutionPhase};
use khora_core::gpu::DeviceCaps;
use khora_core::lane::io::PassSlot;
use khora_data::render::{ResourceId, ScenePassSlot};

use crate::families::{agent_on, headless_scene, registration_of, EVERY_CAP};
use crate::protocol::request;

/// Returns the rows the render agent offers on a device of `caps`, before
/// any frame, each with its quality.
fn menu_on(caps: &DeviceCaps) -> Vec<(StrategyId, f32)> {
    let offer = agent_on("renderer", caps).offer(&request());
    (offer.rows.iter())
        .map(|row| (row.id, row.quality))
        .collect()
}

/// **Three rows on a capable device, each at its quality.** Before any frame
/// nothing is priced, so each row is offered at its level's impact.
#[test]
fn the_render_agent_offers_three_rows_at_their_quality() {
    assert_eq!(
        menu_on(&EVERY_CAP),
        [(LowPower, 0.4), (Balanced, 1.0), (HighPerformance, 1.0)]
    );
}

/// **Forward+ needs storage buffers and compute shaders.** On a device
/// lacking either, or with no device at all, it leaves the menu; the unlit
/// and forward lanes stay.
#[test]
fn forward_plus_leaves_the_menu_without_storage_buffers_or_compute() {
    for (storage_buffers, compute) in [(false, false), (true, false), (false, true)] {
        let caps = DeviceCaps {
            storage_buffers,
            compute,
            ..DeviceCaps::default()
        };
        assert_eq!(
            menu_on(&caps),
            [(LowPower, 0.4), (Balanced, 1.0)],
            "{caps:?}: no Forward+"
        );
    }
}

/// **The renderer runs after the shadows by phase**, whose frame its lit
/// lanes read from the deck: the order comes from the phases and the deck
/// read boot checks, not from a dependency on the shadows agent's name.
#[test]
fn the_shadows_phase_runs_before_the_renderers() {
    let place = |id| {
        let phase = registration_of(id).phase;
        (ExecutionPhase::DEFAULT_ORDER.iter()).position(|p| *p == phase)
    };
    assert!(place("shadows") < place("renderer"));
}

/// **The scene pass reads the shadow atlas, always.** A lit lane binds the
/// shadows family's atlas, or its own neutral one when there is none, so the
/// scene pass is ordered after the shadow pass whatever was drawn; it writes
/// the colour and the depth.
#[test]
fn the_scene_pass_reads_the_shadow_atlas() {
    let descriptor = ScenePassSlot::descriptor();
    assert!(
        descriptor.reads.contains(&ResourceId::ShadowAtlas),
        "{:?}",
        descriptor.reads
    );
    assert!(descriptor.writes.contains(&ResourceId::Color));
    assert!(descriptor.writes.contains(&ResourceId::Depth));
}

/// **Boot checks the shadow frame read.** Without the shadows family no
/// earlier phase writes the shadow frame, and boot says so, naming the slot:
/// the `#[deck] Option<&ShadowFrame>` input is what orders the renderer after
/// the shadows.
#[test]
fn boot_refuses_the_render_family_without_a_shadow_frame_writer() {
    let checked = check_registrations(
        &[registration_of("renderer")],
        &headless_scene(),
        &EVERY_CAP,
    );

    match checked {
        Err(BootError::DeckReadWithoutEarlierWriter { family, slot, .. }) => {
            assert_eq!(family, "render");
            assert!(slot.ends_with("ShadowFrame"), "the slot named: {slot}");
        }
        other => panic!("expected the shadow frame read refused, got {other:?}"),
    }
}

// ─── The agent ──────────────────────────────────────────────────────────────
