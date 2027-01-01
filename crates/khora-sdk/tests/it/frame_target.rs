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

use crate::rig::{boot, App};
use khora_sdk::{FrameTarget, Runtime};

/// **The frame target an application provides is the one the DCC aims for.**
#[test]
fn the_frame_target_an_application_provides_reaches_the_dcc() {
    let cinematic = App::idle().providing(|runtime| {
        runtime.resources.insert(FrameTarget::Rate(30.0));
    });
    let engine = boot(cinematic, Runtime::new());

    let dcc = engine.dcc().expect("the bootstrap starts the DCC");
    assert_eq!(dcc.get_context().frame_target, FrameTarget::Rate(30.0));
}
