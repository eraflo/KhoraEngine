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

use std::time::Duration;

use khora_sdk::{EngineApp, EngineCore};

/// The frames waited for something before a test gives up: ten seconds at least.
const MAX_FRAMES: usize = 1_000;

/// Runs one frame, then leaves the DCC's and the background's threads time to work.
pub fn frame<A: EngineApp>(engine: &mut EngineCore<A>) {
    engine.tick();
    std::thread::sleep(Duration::from_millis(10));
}

/// Runs `count` frames.
pub fn frames<A: EngineApp>(engine: &mut EngineCore<A>, count: usize) {
    for _ in 0..count {
        frame(engine);
    }
}

/// Runs frames until `done` holds, and returns how many it took; panics naming `what` if it never does.
#[track_caller]
pub fn until<A: EngineApp>(
    engine: &mut EngineCore<A>,
    what: &str,
    mut done: impl FnMut(&mut EngineCore<A>) -> bool,
) -> usize {
    let mut taken = 0;
    until_some(engine, what, |engine| {
        taken += 1;
        done(engine).then_some(taken)
    })
}

/// Runs frames until `found` finds something, and returns it; panics naming `what` if it never does.
#[track_caller]
pub fn until_some<A: EngineApp, T>(
    engine: &mut EngineCore<A>,
    what: &str,
    mut found: impl FnMut(&mut EngineCore<A>) -> Option<T>,
) -> T {
    for _ in 0..MAX_FRAMES {
        frame(engine);
        if let Some(found) = found(engine) {
            return found;
        }
    }
    panic!("waited {MAX_FRAMES} frames for {what}");
}
