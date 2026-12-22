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

//! The frame rate an application aims for reaches the DCC.

use khora_sdk::{
    EngineApp, EngineCore, FrameTarget, GameWorld, InputEvent, PhaseProvider, Runtime, WindowConfig,
};

/// An application that provides a target of 30 frames a second.
struct Cinematic;

impl PhaseProvider for Cinematic {}
impl EngineApp for Cinematic {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Cinematic
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(FrameTarget::Rate(30.0));
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// **The frame target an application provides is the one the DCC aims for.**
#[test]
fn the_frame_target_an_application_provides_reaches_the_dcc() {
    let mut engine = EngineCore::<Cinematic>::new();
    engine.bootstrap(Cinematic, Runtime::new());

    let dcc = engine.dcc().expect("the bootstrap starts the DCC");
    assert_eq!(dcc.get_context().frame_target, FrameTarget::Rate(30.0));
}
