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

//! The typed columns a page holds, and the ticks their writes leave.

pub(super) mod any_vec;
pub(super) mod column_ops;
pub(super) mod column_ticks;
pub(super) mod marker_column;
pub(super) mod mut_guard;
pub(super) mod page_column;
pub mod soa;
pub(super) mod tick;
pub(super) mod tick_cell;

pub(crate) use mut_guard::ColumnWrites;
