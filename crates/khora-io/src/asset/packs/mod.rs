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

//! Writing a project's assets into packs, and reading them back.

pub(super) mod container;
pub(super) mod manifest;
pub(super) mod manifest_entry;
pub(super) mod pack;
pub(super) mod pack_builder;
pub(super) mod pack_header;
pub mod pack_key;
pub(super) mod packed_file;
pub mod signing;
