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

//! The checkpoints of a [`GameWorld`]: a moment to come back to, in memory.

use khora_io::checkpoints::{Checkpoint, CheckpointRefused};

use super::GameWorld;

impl GameWorld {
    /// Lays a checkpoint: this world as it is now, to come back to without a file.
    ///
    /// Several may be laid over one another. See the book: concepts/saves.md, "Checkpoints".
    ///
    /// # Errors
    ///
    /// [`CheckpointRefused`] past the number `CheckpointConfig` allows.
    pub fn lay_checkpoint(&mut self) -> Result<(), CheckpointRefused> {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).lay(&mut self.world)
    }

    /// Goes back to the checkpoint laid last, which stays laid; `false` when there is none.
    ///
    /// Done at the next frame's boundary, once the scene loads filed before it landed.
    /// A world no engine runs goes back at once.
    pub fn return_to_checkpoint(&mut self) -> bool {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).go_back(&mut self.world)
    }

    /// Keeps what was played since the checkpoint laid last, and forgets it; `false` when there is none.
    pub fn keep_checkpoint(&mut self) -> bool {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).keep(&mut self.world)
    }

    /// Forgets every checkpoint, and every return not done yet; this world stays as it is.
    ///
    /// Call it before this world becomes another level.
    pub fn forget_checkpoints(&mut self) {
        let engine = self.checkpoints.as_deref();
        engine
            .unwrap_or(&self.laid_here)
            .forget_all(&mut self.world);
    }

    /// Returns how many checkpoints are laid.
    pub fn checkpoints(&self) -> usize {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).laid(&self.world)
    }

    /// Returns the checkpoint laid first, to read this world as it was then; `None` with none laid.
    pub fn first_checkpoint(&self) -> Option<Checkpoint<'_>> {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).first_laid(&self.world)
    }

    /// Returns whether a return to a checkpoint is asked for and not done yet.
    pub fn is_returning(&self) -> bool {
        let engine = self.checkpoints.as_deref();
        engine.unwrap_or(&self.laid_here).is_returning()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_io::checkpoints::{CheckpointConfig, CheckpointHub};

    use super::*;

    /// The hub given is the one the world's gestures go through: its bound holds from then on.
    #[test]
    fn the_checkpoints_given_are_the_ones_the_world_uses() {
        let mut world = GameWorld::new();
        let hub = CheckpointHub::new(CheckpointConfig { max_laid: 1 }, None);
        world.set_checkpoints(Arc::new(hub));

        assert!(world.lay_checkpoint().is_ok());
        let refused = world.lay_checkpoint();
        assert!(matches!(
            refused,
            Err(CheckpointRefused::TooMany { max: 1 })
        ));
        assert_eq!(world.checkpoints(), 1);
    }
}
