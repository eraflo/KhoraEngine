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
//! An editor's commands in the engine's frames, played by hand in their order: the
//! transport before the frame, the boundary, the update, the background behind it.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

use khora_sdk::editor_ui::{EditorRequest, Transport};
use khora_sdk::khora_core::agent::gorna::AgentId;
use khora_sdk::khora_core::agent::Activation;
use khora_sdk::prelude::ecs::Name;
use khora_sdk::prelude::{SharedTime, Time};
use khora_sdk::{EditorState, GameWorld, PlayMode, Runtime, SceneLoadHub};

use super::scene_loads::{self, SETTLE_FRAMES};
use crate::commands::{
    finish_stop, land_scene_loads, open_scene_dispatch, process_transport, PLAY_FAMILIES,
};
use crate::project_vfs::ProjectReads;

/// A family the transport leaves alone.
pub(crate) const RENDERER: AgentId = AgentId::new("renderer");

/// The engine an editor runs on: a runtime with its activation, its clock, its scene loads
/// and its checkpoints.
pub(crate) struct EditorFrames {
    pub(crate) runtime: Runtime,
    pub(crate) activation: Arc<Activation>,
    time: SharedTime,
}

impl EditorFrames {
    /// Returns the frames of an engine over nothing but what a play needs.
    pub(crate) fn new() -> Self {
        Self::over(Runtime::new())
    }

    /// Returns the frames of the engine of `runtime`, given what a play needs beside.
    pub(crate) fn over(mut runtime: Runtime) -> Self {
        let activation = Arc::new(Activation::new(PLAY_FAMILIES.into_iter().chain([RENDERER])));
        let time: SharedTime = Arc::new(RwLock::new(Time::default()));
        runtime.resources.insert(Arc::clone(&activation));
        runtime.resources.insert(Arc::clone(&time));
        scene_loads::install(&mut runtime);
        Self {
            runtime,
            activation,
            time,
        }
    }

    /// Returns a world the engine runs, empty.
    pub(crate) fn world(&self) -> GameWorld {
        scene_loads::engine_world(&self.runtime)
    }

    pub(crate) fn hub(&self) -> Arc<SceneLoadHub> {
        scene_loads::hub(&self.runtime)
    }

    /// Returns the families off once the frame boundary settles what was asked.
    pub(crate) fn off_at_the_boundary(&self) -> BTreeSet<AgentId> {
        self.activation.settle();
        self.activation.inactive()
    }

    /// Returns how fast the engine's clock runs.
    pub(crate) fn clock_scale(&self) -> f32 {
        self.time.read().expect("the clock").scale()
    }

    /// The editor's part before the frame: its transport runs.
    pub(crate) fn before(&self, world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
        process_transport(world, state, &self.runtime);
    }

    /// The frame's boundary: the families settle, then the loads land and the returns are done.
    pub(crate) fn boundary(&self, world: &mut GameWorld) {
        self.activation.settle();
        scene_loads::boundary(&self.runtime, world);
    }

    /// The background's part of a frame: the loads filed are prepared.
    pub(crate) fn background(&self) {
        scene_loads::background(&self.runtime);
    }

    /// One whole frame, the update only finishing what the boundary did: a Stop, then the
    /// scenes that landed.
    pub(crate) fn frame(&self, world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
        self.before(world, state);
        self.boundary(world);
        end_a_stop(world, state);
        land_scene_loads(world, state, &self.hub());
        self.background();
    }

    /// Frames enough for whatever is in flight to land, and for a former one to come back.
    pub(crate) fn settle(&self, world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
        for _ in 0..SETTLE_FRAMES {
            self.frame(world, state);
        }
    }

    /// Asks `transport`, as its button does, in a whole frame.
    pub(crate) fn press(
        &self,
        transport: Transport,
        world: &mut GameWorld,
        state: &Arc<Mutex<EditorState>>,
    ) {
        ask(state, EditorRequest::Transport(transport));
        self.frame(world, state);
    }

    /// Starts a play; panics when it is refused.
    pub(crate) fn play(&self, world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
        self.press(Transport::Play, world, state);
        assert_eq!(play_mode(state), PlayMode::Playing, "the premise: playing");
    }

    /// Opens the scene file at `path`, of no project, and plays the frames in which it lands.
    pub(crate) fn open(&self, world: &mut GameWorld, state: &Arc<Mutex<EditorState>>, path: &Path) {
        let reads = ProjectReads::default();
        open_scene_dispatch(None, world, state, &self.hub(), &reads, path)
            .expect("the scene is filed");
        self.settle(world, state);
        assert!(
            state.lock().expect("the editor state").opening.is_empty(),
            "the scene did not land within {SETTLE_FRAMES} frames"
        );
    }
}

/// Ends the Stop under way in `state`, if one is and the world is back.
pub(crate) fn end_a_stop(world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) -> bool {
    is_restoring(state) && finish_stop(world, state)
}

/// Asks `request` of the editor, as a panel does.
pub(crate) fn ask(state: &Arc<Mutex<EditorState>>, request: EditorRequest) {
    state
        .lock()
        .expect("the editor state")
        .push_request(request);
}

pub(crate) fn play_mode(state: &Arc<Mutex<EditorState>>) -> PlayMode {
    state.lock().expect("the editor state").play_mode
}

/// Returns whether a Stop is under way.
pub(crate) fn is_restoring(state: &Arc<Mutex<EditorState>>) -> bool {
    state.lock().expect("the editor state").restoring
}

/// Returns the families a play switches on.
pub(crate) fn play_families() -> BTreeSet<AgentId> {
    PLAY_FAMILIES.into_iter().collect()
}

/// Returns the names in `world`, sorted, one for each entity that has it.
pub(crate) fn names(world: &GameWorld) -> Vec<String> {
    let mut names: Vec<String> = world
        .iter_entities()
        .filter_map(|entity| world.get_component::<Name>(entity))
        .map(|name| name.as_str().to_owned())
        .collect();
    names.sort();
    names
}

/// Asserts no checkpoint is left on `world`, nor a return on its way.
pub(crate) fn assert_nothing_laid(world: &GameWorld) {
    assert_eq!(world.checkpoints(), 0, "a checkpoint is left");
    assert!(!world.is_returning(), "a return is left");
}
