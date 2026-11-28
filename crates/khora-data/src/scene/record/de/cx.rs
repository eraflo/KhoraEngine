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

//! [`Cx`], what every nested reader of one record shares.

use crate::scene::record::watch::Watcher;
use crate::scene::record::ReferenceReader;

/// What every nested reader shares: the references to resolve and the
/// watcher to tell.
pub(in crate::scene::record) struct Cx<'r> {
    pub(in crate::scene::record) references: &'r mut dyn ReferenceReader,
    pub(in crate::scene::record) watch: &'r mut dyn Watcher,
}
