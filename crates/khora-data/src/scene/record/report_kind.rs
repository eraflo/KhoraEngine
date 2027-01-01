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

//! [`ReportKind`], what a load or a save says it did.

/// What a load did to one place in a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReportKind {
    /// The save predates this field; it took its default.
    Defaulted,
    /// The value was dropped, not loaded.
    ///
    /// At a field (its path): the code does not have this field, or it holds
    /// a value of another type. At a whole component (an empty path): the
    /// value lives only in the session that wrote it (a mesh made in code,
    /// see `ComponentRegistration::session_only`), so the file cannot hold it;
    /// the entity loads without that component.
    Dropped,
    /// The save wrote this field, or variant, under an older name.
    Renamed {
        /// The name the save used.
        from: String,
    },
    /// A number was read at another type than it was written, without loss:
    /// a wider one, or a narrower one when the value is exact.
    Widened,
    /// The save holds a component type declared retired; it was skipped.
    Retired,
    /// A component no save keeps was left out.
    ///
    /// On a load: the save holds a component the engine derives or keeps
    /// while running; it was skipped, and is rebuilt. On a save: the value
    /// lives only in this session (a mesh made in code); the entity was saved
    /// without it.
    NotSaved,
    /// A reference named an entity the save does not hold.
    DeadReference,
    /// A game save changed an entity its scene does not have: the scene's
    /// removal wins, and the save's changes to it were dropped.
    RemovedFromScene,
    /// The value was kept as written, but the component's check says the
    /// engine cannot use it (a camera whose near plane sits at its eye).
    Unusable {
        /// What the check says is wrong, naming the value.
        message: String,
    },
    /// Nothing was added: of the load, or of one entity.
    ///
    /// A load was prepared for another world, or failed when prepared again after the world's
    /// components changed. What a stamp brings an entity was not, it being away with its zone.
    NotLoaded {
        /// Why it could not.
        reason: String,
    },
    /// The game and the scene both changed the value; the game's was kept.
    ///
    /// An empty path: both gave the entity the component. No component: both
    /// made the entity.
    BothChanged,
    /// The two sides' changes could not hold together, so one was kept whole.
    ///
    /// On a component whose check refuses the two merged: the game's. On a
    /// `Parent` that would close a loop: the scene's.
    MergeRefused,
    /// An imprint was written whole, its stamp unreadable: a change of the stamp
    /// does not reach that copy until it is saved again.
    WrittenWhole {
        /// Why the stamp could not be read.
        reason: String,
    },
    /// The studio's directive changed the save there, before it was laid over its level.
    Directed {
        /// The name of the directive.
        directive: String,
    },
    /// A directive of the studio was not applied: it changed nothing, and is tried at the next load.
    DirectiveUnmet {
        /// The name of the directive; empty when the file that holds them all cannot be read.
        directive: String,
        /// Why it could not be.
        reason: String,
    },
}
