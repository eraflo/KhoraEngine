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

//! Where a stamp is read from: its file, the revision held, or another source seen otherwise.

mod as_filed;
mod as_laid;
mod except;
mod frozen;
mod laid_stamps;
mod library;
mod read_once;
mod without;

pub(super) use as_filed::AsFiled;
pub(super) use as_laid::AsLaid;
pub(super) use except::Except;
pub use frozen::FrozenStamps;
pub use laid_stamps::LaidStamps;
pub use library::StampLibrary;
pub(super) use read_once::ReadOnce;
pub(in crate::scene) use without::Without;
