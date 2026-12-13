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

//! [`Wanted`]: which sources a residency makes a copy of.

/// Which sources a residency makes a device copy of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// Every source of its kind something names: a reference in a component,
    /// a resource or a script field, or a value a named copy names.
    Named,
    /// Only the sources another residency's copies depend on, asked for by that residency.
    Dependency,
    /// Only the sources one of the listed reference holders names, by its registered name.
    ///
    /// A source something else names, and nothing listed does, gets no copy.
    NamedBy(&'static [&'static str]),
}
