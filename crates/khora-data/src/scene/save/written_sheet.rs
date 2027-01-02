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

//! One sheet of a game as it is written: its file, what it leaves out, whom it names.

use std::collections::HashSet;
use std::sync::Arc;

use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;

use super::{capture_save_among, digest_under, write_save_file};
use crate::ecs::{Dormant, EntityDirectory, World};
use crate::scene::away::LevelRead;
use crate::scene::load::elsewhere::{Elsewhere, SheetNames};
use crate::scene::record::ReportEntry;
use crate::scene::stamp::Without;
use crate::scene::{Away, SaveError, SceneEncoding, StampSource};

/// A sheet written: a zone's, or the game's own.
pub(in crate::scene) struct WrittenSheet {
    pub(in crate::scene) file: SceneFile,
    /// What it could not write as it is.
    pub(in crate::scene) left_out: Vec<ReportEntry>,
    /// Whom its values name outside it.
    pub(in crate::scene) names: SheetNames,
    /// The entities it draws, not its level; for one read from a file, those that came from
    /// another level alone.
    pub(in crate::scene) drawn: Vec<PersistentId>,
    /// Those of them it draws whole, not as part of an imprint; none for one read from a file.
    pub(in crate::scene) whole: Vec<PersistentId>,
    /// Those that came from its level and are not of it, elsewhere or drawn here, as that
    /// level had them.
    pub(in crate::scene) gone: Vec<Arc<Away>>,
}

impl WrittenSheet {
    /// Writes how `world` differs from what `level` has of the place, with `encoding`; from
    /// nothing, for a game without a level of its own.
    ///
    /// The entities outside `world` are who `directory` says. Of `back`, those that came back
    /// from elsewhere, the ones `level` lacks are away still.
    ///
    /// # Errors
    ///
    /// As [`capture_save`](super::capture_save), or the encoding cannot write it.
    pub(in crate::scene) fn of(
        world: &World,
        level: Option<&LevelRead>,
        directory: &EntityDirectory,
        back: &[Arc<Away>],
        stamps: &dyn StampSource,
        encoding: &dyn SceneEncoding,
    ) -> Result<Self, SaveError> {
        let elsewhere = Elsewhere::of(directory, None, SheetNames::default());
        let below = level.map(|read| read.level.of_the_place());
        let below = below.unwrap_or_default();
        let id = level.map(|read| read.id);
        let mut captured = capture_save_among(world, id, &below, stamps, Some(&elsewhere))?;
        // One the place goes without is not under it, though it can be read again since.
        let gaps = world.query::<&Dormant>();
        let gaps = gaps.flat_map(|dormant| dormant.needs.iter().copied());
        let there = Without::new(stamps, gaps);
        let ground = level.map(|read| &read.ground);
        captured.save.over = Some(digest_under(&captured.save, ground, &there));
        let erased = captured.save.sheet.erased.iter().copied();
        let gone: HashSet<_> = erased.collect();
        // Those that went or died with them: what stayed is none of theirs.
        let is_noted = |id| gone.contains(&id);
        let away = gone.iter().copied();
        let away = away.filter(|id| directory.knows(*id) && !directory.is_waiting(*id));
        let gone = level.map(|read| Away::of(&read.level, read.id, away, is_noted, stamps));
        let drawn: HashSet<_> = captured.drawn.iter().copied().collect();
        let back = back.iter();
        let back = back.filter_map(|away| away.retaining(|id| drawn.contains(&id)));
        let file = write_save_file(&captured.save, encoding);
        Ok(Self {
            file: file.map_err(|error| SaveError::Encoding(error.0))?,
            left_out: captured.report,
            names: elsewhere.into_names(),
            drawn: captured.drawn,
            whole: captured.whole,
            gone: gone
                .transpose()?
                .flatten()
                .into_iter()
                .chain(back)
                .collect(),
        })
    }
}
