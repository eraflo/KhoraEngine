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

//! The behavior around the code being compiled.

use std::collections::HashMap;

use super::Shape;
use crate::vm::BehaviorLayout;

/// The behavior and the state whose members are being compiled; empty for a free function.
#[derive(Default)]
pub(super) struct BehaviorScope {
    /// The layout of the behavior being compiled, so `become` can resolve a
    /// state name to the discriminant it writes.
    pub(super) behavior: Option<BehaviorLayout>,
    /// The state whose members or entry defaults are being compiled.
    ///
    /// A bare call finds that state's methods first.
    pub(super) state: Option<String>,
    /// Fields of the behavior being compiled, by name.
    ///
    /// Empty while compiling a free function, which is what makes a stray
    /// field name there an ordinary "no such variable" rather than a silent
    /// read of slot zero.
    pub(super) fields: HashMap<String, (u16, Shape)>,
    /// The behavior's own fields, without any state's: the scope a state's
    /// defaults add that state's data to, whichever member enters it.
    pub(super) behavior_fields: HashMap<String, (u16, Shape)>,
}
