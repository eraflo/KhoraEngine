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

//! The gate's steps, what lets one be skipped, and how a test failing under
//! load is judged. It prints nothing: `cargo xtask gate` prints what it returns.

pub mod issue_draft;
pub mod receipt;
pub mod runner;
pub mod step;
pub mod summary;
pub mod test_report;
pub mod tree_state;
pub mod unstable;

pub use issue_draft::*;
pub use receipt::*;
pub use runner::*;
pub use step::*;
pub use summary::*;
pub use test_report::*;
pub use tree_state::*;
pub use unstable::*;
