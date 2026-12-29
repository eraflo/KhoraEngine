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

//! What a checkpoint holds, read while it is laid.

use khora_data::ecs::WorldPhoto;
use khora_data::scene::HeldStamps;

/// A checkpoint laid on a world: that world as it was then, to be read or saved.
///
/// See the book: concepts/saves.md, "Checkpoints".
#[derive(Debug)]
pub struct Checkpoint<'w> {
    /// The world as it was.
    pub photo: &'w WorldPhoto,
    /// The stamps its imprints were laid from; `None` when no engine runs the world.
    pub stamps: Option<HeldStamps>,
}
