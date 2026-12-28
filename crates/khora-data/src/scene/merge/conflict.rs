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

//! [`MergeConflict`], one thing two versions of a scene disagree on.

use khora_core::ecs::PersistentId;

/// One place two versions of a scene changed apart, and which was kept.
///
/// Displays as one sentence naming the entity, the place and what was kept.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MergeConflict {
    /// The entity they disagree on.
    pub entity: PersistentId,
    /// Its `Name` in the merged scene, when it has one there.
    pub name: Option<String>,
    /// The component, by name; `None` when it is the entity itself.
    pub component: Option<String>,
    /// Where inside the component, as a report writes it; empty for the whole.
    pub path: String,
    /// What each side did, and so what was kept.
    pub kind: MergeConflictKind,
}

impl std::fmt::Display for MergeConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.name {
            Some(name) => write!(f, "\"{name}\" ({:#x})", self.entity.to_bits())?,
            None => write!(f, "entity {:#x}", self.entity.to_bits())?,
        }
        if let Some(component) = &self.component {
            write!(f, ", `{component}")?;
            if !self.path.is_empty() {
                write!(f, ".{}", self.path)?;
            }
            write!(f, "`")?;
        }
        f.write_str(match self.kind {
            MergeConflictKind::BothChanged => ": both changed it, ours is kept",
            MergeConflictKind::ErasedByOurs => {
                ": ours erased it and theirs changed it, theirs is kept"
            }
            MergeConflictKind::ErasedByTheirs => {
                ": theirs erased it and ours changed it, ours is kept"
            }
            MergeConflictKind::TakenOffByOurs => {
                ": ours took it off and theirs changed it, theirs is kept"
            }
            MergeConflictKind::TakenOffByTheirs => {
                ": theirs took it off and ours changed it, ours is kept"
            }
            MergeConflictKind::Refused => {
                ": the engine cannot use the two changes together, ours is kept"
            }
            MergeConflictKind::Loop => {
                ": the two moves hang it under itself, ours is kept and theirs undone"
            }
            MergeConflictKind::Unfit => {
                ": one side's value does not fit the type its field now has, it is lost"
            }
        })
    }
}

/// What two versions of a scene did that cannot both stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MergeConflictKind {
    /// Both changed it, apart: ours is kept.
    BothChanged,
    /// Ours erased the entity, theirs changed it: it is kept, as theirs has it.
    ErasedByOurs,
    /// Theirs erased the entity, ours changed it: it is kept, as ours has it.
    ErasedByTheirs,
    /// Ours took the component off, theirs changed it: it is kept, as theirs has it.
    TakenOffByOurs,
    /// Theirs took the component off, ours changed it: it is kept, as ours has it.
    TakenOffByTheirs,
    /// The two changes together make a value the component's check refuses: ours is kept whole.
    Refused,
    /// The two moves close a loop of parents: theirs is undone.
    Loop,
    /// A side changed a value the field's type, changed since, has no form for: it is lost.
    Unfit,
}
