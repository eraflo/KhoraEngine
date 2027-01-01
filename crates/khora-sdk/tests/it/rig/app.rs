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

use khora_sdk::{
    EngineApp, GameWorld, InputEvent, LivenessConfig, PhaseProvider, Runtime, WindowConfig,
};

use super::switch_scripts;

type Setup = Box<dyn FnOnce(&mut GameWorld, &Runtime) + Send + Sync>;
type Provide = Box<dyn Fn(&mut Runtime) + Send + Sync>;
type Update = Box<dyn FnMut(&mut GameWorld) + Send + Sync>;

/// An app that does what its test hands it, and nothing else.
#[derive(Default)]
pub struct App {
    setup: Option<Setup>,
    provide: Option<Provide>,
    update: Option<Update>,
}

impl App {
    /// Returns an app that does nothing: a game whose scripts run.
    pub fn idle() -> Self {
        Self::default()
    }

    /// Returns an app whose setup switches the scripts off, as an editor editing a scene does.
    pub fn editing() -> Self {
        Self::idle().setting_up(|_, runtime| switch_scripts(runtime, false))
    }

    /// Returns an app under which an asset nothing names is freed at the first maintenance that sees
    /// it, not after thirty seconds.
    pub fn freeing_at_once() -> Self {
        Self::idle().providing(|runtime| {
            runtime.resources.insert(LivenessConfig {
                min_dormant_runs: 0,
                max_dormant_seconds: 0.0,
                ..LivenessConfig::default()
            });
        })
    }

    /// Returns this app, doing `setup` in place of its own.
    pub fn setting_up(
        mut self,
        setup: impl FnOnce(&mut GameWorld, &Runtime) + Send + Sync + 'static,
    ) -> Self {
        self.setup = Some(Box::new(setup));
        self
    }

    /// Returns this app, installing in the runtime what `provide` does.
    pub fn providing(mut self, provide: impl Fn(&mut Runtime) + Send + Sync + 'static) -> Self {
        self.provide = Some(Box::new(provide));
        self
    }

    /// Returns this app, doing `update` on each frame.
    pub fn updating(mut self, update: impl FnMut(&mut GameWorld) + Send + Sync + 'static) -> Self {
        self.update = Some(Box::new(update));
        self
    }
}

impl PhaseProvider for App {}

impl EngineApp for App {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }

    fn new() -> Self {
        Self::idle()
    }

    fn setup(&mut self, world: &mut GameWorld, runtime: &Runtime) {
        if let Some(setup) = self.setup.take() {
            setup(world, runtime);
        }
    }

    fn provide(&self, runtime: &mut Runtime) {
        if let Some(provide) = &self.provide {
            provide(runtime);
        }
    }

    fn update(&mut self, world: &mut GameWorld, _inputs: &[InputEvent]) {
        if let Some(update) = &mut self.update {
            update(world);
        }
    }
}
