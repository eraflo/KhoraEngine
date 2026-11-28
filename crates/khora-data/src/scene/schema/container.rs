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

//! [`Container`], the shape of a named struct or enum in a traced schema.

use khora_core::asset::AssetKind;

use super::{Fields, Format, Payload};

/// The shape of a named struct or enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Container {
    Unit,
    Tuple(Vec<Format>),
    Struct(Fields),
    /// Each variant, in declaration order, and its payload once traced.
    Enum(Vec<(&'static str, Option<Payload>)>),
    /// A value writing its own record that names an asset: the format it
    /// holds, the kind it names, and its local source's schema fingerprint.
    Own {
        held: Format,
        kind: AssetKind,
        local: u64,
    },
}
