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

//! What a save leaves an instance to do.

use crate::script::runtime::Pending;

/// What an instance restored from a save has still to announce and to take up again.
#[derive(Debug, Default)]
pub struct Restored {
    /// Whether `OnLoad` is owed or part-way: the instance was restored from a
    /// save and has not finished announcing it.
    pub loading: bool,
    /// The body a save restored, waiting behind a lifecycle hook part-way —
    /// `OnLoad`, or an `OnSpawn` still owed.
    pub after_load: Option<Pending>,
}
