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

//! Finding a project's assets and what each depends on.

pub(crate) mod dependencies;
pub(super) mod external_file_lister_registration;
pub(super) mod external_file_record;
pub(super) mod index;
pub(super) mod index_builder;
pub(super) mod index_hub;
pub(super) mod left_out_file;
pub(super) mod left_out_reason;
pub(super) mod sub_asset_lister_registration;
