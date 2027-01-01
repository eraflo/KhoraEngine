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

use std::sync::{Arc, Mutex};

use khora_sdk::khora_core::sync::LockExt;
use khora_sdk::{EngineApp, EngineCore, GameWorld, Runtime};

use super::App;

/// Boots an engine running `app` over `runtime`.
pub fn boot<A: EngineApp>(app: A, runtime: Runtime) -> EngineCore<A> {
    let mut engine = EngineCore::new();
    engine.bootstrap(app, runtime);
    engine
}

/// Boots an engine running `app`, and returns with it what `setup` made in the app's setup.
pub fn boot_setting_up<T: Send + 'static>(
    app: App,
    runtime: Runtime,
    setup: impl FnOnce(&mut GameWorld, &Runtime) -> T + Send + Sync + 'static,
) -> (EngineCore<App>, T) {
    let made = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&made);
    let app = app.setting_up(move |world, runtime| {
        let value = setup(world, runtime);
        *slot.lock_recovered() = Some(value);
    });
    let engine = boot(app, runtime);
    let made = made.lock_recovered().take();
    (engine, made.expect("the boot runs the app's setup"))
}
