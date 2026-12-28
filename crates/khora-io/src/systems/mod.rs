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

//! The data systems khora-io registers into the engine tick: what the
//! `loading` family hands back, asset resolution and reload, shader reload.

pub mod asset_index_intake;
pub mod asset_intake;
pub mod asset_reload;
pub mod asset_resolver;
pub mod imprint_follow;
pub mod scene_intake;
pub mod script_compile_intake;
pub mod shader_hot_reload;
