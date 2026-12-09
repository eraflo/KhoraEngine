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

//! [`Resolved`], what one run of the asset resolver did.

/// What one run of the asset resolver did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Resolved {
    /// The rows of registered holders read because they were written since the last run.
    pub(super) rows_read: usize,
    /// Whether every holder, every resource and every stored value was read
    /// whole, as an event asked.
    pub(super) reconciled: bool,
    /// How many named assets were asked of the asset service.
    pub(super) requested: usize,
}
