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

//! Two versions of one scene merged against the version both started from.

mod conflict;
mod declarations;
mod fate;
mod order;
mod reading;
mod scenes;
mod sheet_parts;
mod sheets;
mod side;
mod unfit;
mod value;

pub use conflict::{MergeConflict, MergeConflictKind};

use declarations::declarations;
use reading::read;
use scenes::merge;
use unfit::unfit;

use super::load::load_failure::LoadFailure;
use super::scene_record::SceneRecord;

/// One scene made of two, and what the two disagreed on.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneMerge {
    /// The merged scene, as this build writes it.
    pub record: SceneRecord,
    /// Where a choice was made for the author, in the order of the record's entities.
    pub conflicts: Vec<MergeConflict>,
}

/// Merges `ours` and `theirs`, two edits of `base`, by entity, component and value.
///
/// What only one of them changed is taken from it; what both did is settled,
/// and told in [`SceneMerge::conflicts`]. With no conflict, the merge is the
/// same whichever of the two is `ours`. An empty `base` is no common ancestor.
/// No stamp is read: an imprint is merged as its link and its differences.
///
/// # Errors
/// One of the three does not read in this build: an unknown component, say.
pub fn merge_scenes(
    base: &SceneRecord,
    ours: &SceneRecord,
    theirs: &SceneRecord,
) -> Result<SceneMerge, LoadFailure> {
    let (declared, apart) = declarations(base, ours, theirs);
    let (mut was, mut their) = (base.clone(), theirs.clone());
    for field in apart.iter().filter(|field| !field.is_rule) {
        field.take_out_of(&mut was);
        if field.is_ours {
            field.take_out_of(&mut their);
        }
    }
    let read = |side| read(side, &declared);
    let ((was, _), (our, by_ours), (their, by_theirs)) = (read(&was)?, read(ours)?, read(&their)?);
    let mut lost = unfit(base, ours, &by_ours);
    lost.extend(unfit(base, theirs, &by_theirs));
    Ok(merge([&was, &our, &their], &declared, &apart, lost))
}

#[cfg(test)]
mod tests;
