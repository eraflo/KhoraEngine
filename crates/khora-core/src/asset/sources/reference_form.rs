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

//! [`ReferenceForm`], the form in which a reference names its asset.

use serde::{Deserialize, Serialize};

/// The form in which a reference names its asset: a project file, a value it
/// carries itself, or a value made in code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReferenceForm {
    /// An asset of the project, decoded from its file.
    Asset,
    /// A local source the reference carries, built under the uuid of its content.
    Local,
    /// A value made in code, which only the session holds.
    Made,
}
