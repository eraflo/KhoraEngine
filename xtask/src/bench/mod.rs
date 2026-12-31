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

//! What `cargo xtask bench` makes of a run: the measures criterion left,
//! two versions of the code held against each other, and what is recorded.

pub mod comparison;
pub mod criterion_results;
pub mod filter;
pub mod machine;
pub mod measure;

pub use comparison::*;
pub use criterion_results::*;
pub use filter::*;
pub use machine::*;
pub use measure::*;
