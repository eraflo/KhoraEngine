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

//! What a smoke run's log says once read: its warnings, errors and panics
//! against the reference of known lines, how the run ended, how its frames ran.

pub mod comparison;
pub mod ending;
pub mod frame_times;
pub mod known_line;
pub mod message;
pub mod reference;

pub use comparison::*;
pub use ending::*;
pub use frame_times::*;
pub use known_line::*;
pub use message::*;
pub use reference::*;
