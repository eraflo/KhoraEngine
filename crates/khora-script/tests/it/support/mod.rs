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

//! What the test modules share: compiling a source, reading what it was
//! refused for, and running what it compiled to.

mod compile;
mod natives;
mod refusals;
mod resume;
mod run;
mod world;

pub use compile::*;
pub use refusals::*;
pub use resume::*;
pub use run::*;
pub use world::*;
