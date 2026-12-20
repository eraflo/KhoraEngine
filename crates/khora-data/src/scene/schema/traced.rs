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

//! [`Traced`], what a type's schema trace says, traced once.

use std::sync::OnceLock;

use serde::de::DeserializeOwned;

use super::{schema_of, AssetPath};

/// What a type's trace says, kept once traced: see [`traced_once`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traced {
    /// The fingerprint of the type's schema.
    pub fingerprint: u64,
    /// Whether every value of the type was traced.
    pub complete: bool,
    /// Whether a value of the type can name an asset, at any depth.
    pub names_assets: bool,
    /// Where a value of the type holds asset references, each with the kind it names.
    pub asset_paths: Vec<AssetPath>,
    /// The first shape the type holds that only a self-describing input can
    /// read, described for a person: see [`Schema::unsupported_shape`](super::Schema::unsupported_shape).
    pub unsupported: Option<String>,
    /// The first field whose value refused every value the trace answered,
    /// described for a person: see [`Schema::stopped_at`](super::Schema::stopped_at).
    pub stopped_at: Option<String>,
}

/// Returns what `T`'s trace says, traced once into `cell`.
///
/// `root_fields` names the fields of `T`, when it is a struct, by their current
/// names in order: a struct also read under older names lists more names than
/// it has fields, so its references could not be placed without them. Empty
/// for any other type. Every caller sharing `cell` passes the same names.
///
/// An incomplete trace is logged as a warning: a snapshot of `name` cannot be
/// guarded, so none is written or read.
pub fn traced_once<'c, T: DeserializeOwned>(
    cell: &'c OnceLock<Traced>,
    name: &str,
    root_fields: &[&'static str],
) -> &'c Traced {
    cell.get_or_init(|| {
        let schema = schema_of::<T>();
        if !schema.is_complete() {
            log::warn!(
                "the schema of `{name}` could not be traced in full ({schema}): \
                 it is never snapshotted"
            );
        }
        Traced {
            fingerprint: schema.fingerprint(),
            complete: schema.is_complete(),
            names_assets: schema.names_assets(),
            asset_paths: schema.asset_paths(root_fields),
            unsupported: schema.unsupported_shape().map(str::to_owned),
            stopped_at: schema.stopped_at().map(str::to_owned),
        }
    })
}
