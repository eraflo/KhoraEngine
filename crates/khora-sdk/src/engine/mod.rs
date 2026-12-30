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

//! `EngineCore`, the engine runtime a windowing driver boots and runs frame by frame.
//!
//! The engine owns the DCC, the scheduler, telemetry and the frame loop; the
//! app owns its window, renderer, phases and game logic.

use khora_control::DccService;
use khora_core::event::Channel;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_telemetry::TelemetryService;
use std::sync::Arc;

use crate::traits::EngineApp;
use crate::{GameWorld, InputEvent};

mod app_update;
mod bootstrap;
mod decision_journal;
mod defaults;
mod families;
mod frame;
mod frame_clock;
mod gpu_frames;
mod phase_order;
pub(crate) mod profiles;
pub(crate) mod readiness;
pub(crate) mod refusals;
mod registrations;
mod render_frame;
mod runtime_entries;
mod scheduler_boot;

pub use bootstrap::EngineBootstrap;
pub use readiness::{Readiness, ReadinessHold, ReadinessProgress, ReadinessState, ReadinessTicket};

/// Well-known viewport handle for the primary 3D viewport.
pub const PRIMARY_VIEWPORT: khora_core::ui::editor::viewport_texture::ViewportTextureHandle =
    khora_core::ui::editor::viewport_texture::ViewportTextureHandle(0);

/// The engine runtime, independent of any windowing backend.
///
/// A windowing driver creates it, [`bootstrap`](Self::bootstrap)s it, then runs
/// each frame through [`tick`](Self::tick) or the staged methods.
/// See the book: concepts/the-frame.md, "The six-stage descent".
pub struct EngineCore<A: EngineApp> {
    app: Option<A>,
    game_world: Option<GameWorld>,
    telemetry: Option<TelemetryService>,
    dcc: Option<DccService>,
    scheduler: Option<khora_control::ExecutionScheduler>,
    runtime: Arc<Runtime>,
    /// This frame's OS input, and the frames before it that nobody read.
    ///
    /// A clone of the runtime's channel: the app hook, a `DataSystem` and an
    /// agent each read it from its own position, none taking the others' events.
    input_events: Channel<InputEvent>,
    /// Every registered pass slot, in the order the frame submits them.
    /// Ordered once at boot, which refuses a cycle in their `after` edges.
    passes: Vec<&'static khora_data::render::PassRegistration>,
    /// The lane agents, typed, so their lanes are released when the engine
    /// stops.
    lane_agents: Vec<Arc<std::sync::Mutex<khora_agents::lane_agent::LaneAgent>>>,
    /// How long the frame in progress has kept the host busy, reported to
    /// the DCC when the frame closes.
    frame_clock: frame_clock::FrameClock,
    /// The GPU-timed frames whose reports wait for their GPU time.
    gpu_frames: gpu_frames::GpuFrames,
    /// Whether the startup is over — what it waited on landed, or it gave
    /// up — and the app was told.
    startup_over: bool,
    /// Where the DCC's decisions are written at shutdown, when the
    /// `KHORA_RECORD_DECISIONS` variable named a file at boot.
    journal: Option<std::path::PathBuf>,
    /// This machine's profile running this game, when the application keeps
    /// one: read before the DCC starts, written as it learns.
    profiles: Option<profiles::Profiles>,
}

impl<A: EngineApp> EngineCore<A> {
    /// Creates a new, uninitialized engine core.
    pub fn new() -> Self {
        Self {
            app: None,
            game_world: None,
            telemetry: None,
            dcc: None,
            scheduler: None,
            runtime: Arc::new(Runtime::new()),
            input_events: khora_core::platform::input_channel(),
            passes: Vec::new(),
            lane_agents: Vec::new(),
            frame_clock: frame_clock::FrameClock::default(),
            gpu_frames: gpu_frames::GpuFrames::default(),
            startup_over: false,
            journal: None,
            profiles: None,
        }
    }

    /// Queues an input event, read by the next frame.
    pub fn feed_input(&mut self, event: InputEvent) {
        self.input_events.send(event);
    }

    /// Returns the application, once bootstrapped.
    ///
    /// A driver calls the [`EngineApp`] hooks through it between the staged
    /// frame methods.
    pub fn app_mut(&mut self) -> Option<&mut A> {
        self.app.as_mut()
    }

    /// Runs `f` over the application and the game world, both borrowed at once.
    ///
    /// For a hook that reads or writes components, such as gizmo collection.
    /// Does nothing before the bootstrap.
    pub fn with_app_and_world<F>(&mut self, f: F)
    where
        F: FnOnce(&mut A, &mut GameWorld),
    {
        if let (Some(app), Some(world)) = (self.app.as_mut(), self.game_world.as_mut()) {
            f(app, world);
        }
    }

    /// Replaces the engine-level runtime.
    pub fn set_runtime(&mut self, runtime: Arc<Runtime>) {
        self.runtime = runtime;
    }

    /// Returns a reference to the engine-level runtime.
    pub fn runtime(&self) -> &Arc<Runtime> {
        &self.runtime
    }

    /// Returns a mutable reference to the game world, if initialized.
    pub fn game_world_mut(&mut self) -> Option<&mut GameWorld> {
        self.game_world.as_mut()
    }

    /// Returns the DCC service, if initialized.
    pub fn dcc(&self) -> Option<&DccService> {
        self.dcc.as_ref()
    }

    /// Applies a developer [`EngineHint`](khora_core::agent::gorna::EngineHint)
    /// that biases GORNA arbitration, never game semantics.
    ///
    /// Takes effect on the next arbitration tick; does nothing when the DCC is
    /// not running.
    pub fn set_engine_hint(&self, hint: khora_core::agent::gorna::EngineHint) {
        if let Some(dcc) = &self.dcc {
            dcc.set_hint(hint);
        }
    }

    /// Clears all developer hints for an agent, restoring engine defaults.
    pub fn clear_agent_hints(&self, agent_id: khora_core::agent::gorna::AgentId) {
        if let Some(dcc) = &self.dcc {
            dcc.clear_agent_hints(agent_id);
        }
    }

    /// Returns a snapshot of the hints accumulated per agent; empty when the DCC
    /// is not running.
    pub fn engine_hints(
        &self,
    ) -> std::collections::HashMap<
        khora_core::agent::gorna::AgentId,
        khora_core::agent::gorna::AgentHints,
    > {
        self.dcc.as_ref().map(|d| d.hints()).unwrap_or_default()
    }

    /// Stops the engine and calls the application's `on_shutdown`.
    ///
    /// Every lane gives back what it built on the device, the DCC stops, and
    /// the machine profile and decision journal are written when kept. The
    /// renderer is the application's to shut down: its bootstrap closure made it.
    pub fn shutdown(&mut self) {
        // The work off the frame comes home first, so the lanes it holds are
        // shut down below with the rest.
        if let Some(scheduler) = self.scheduler.as_mut() {
            scheduler.wind_down();
        }
        // Every lane gives back what it built on the device, while the device
        // is still in the runtime.
        let device = self
            .runtime
            .backends
            .get::<Arc<dyn khora_core::renderer::GraphicsDevice>>()
            .cloned();
        for agent in &self.lane_agents {
            let mut gpu = match device.as_deref() {
                Some(device) => khora_core::gpu::GpuSetup::new(device),
                None => khora_core::gpu::GpuSetup::headless(),
            };
            let mut agent = agent.lock_recovered();
            khora_agents::lane_agent::shut_down_lanes(&mut agent, &mut gpu);
        }
        self.lane_agents.clear();
        if let Some(app) = self.app.as_mut() {
            app.on_shutdown();
        }
        // A save asked for just before quitting, there too, is still written.
        let saves = self
            .runtime
            .resources
            .get::<Arc<khora_io::game_saves::GameSaveHub>>();
        if let Some(saves) = saves {
            saves.finish();
        }
        // The DCC stops, then what it learnt of this machine is kept.
        if let Some(dcc) = self.dcc.as_mut() {
            dcc.stop();
        }
        if let (Some(profiles), Some(dcc)) = (self.profiles.take(), self.dcc.as_ref()) {
            profiles.end(dcc);
        }
        if let (Some(path), Some(dcc)) = (self.journal.take(), self.dcc.as_ref()) {
            let trace = dcc.stop_decision_recording();
            match decision_journal::write(&path, &trace) {
                Ok(()) => log::info!(
                    "Decision journal: {} epochs written to {}",
                    trace.epochs.len(),
                    path.display()
                ),
                Err(error) => log::error!(
                    "Decision journal: could not write {}: {error}",
                    path.display()
                ),
            }
        }
        log::info!("Engine shutdown complete.");
    }
}

impl<A: EngineApp> Default for EngineCore<A> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
