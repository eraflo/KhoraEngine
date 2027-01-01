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

use super::{schema_of, AssetPath, TraceSummary, Typing};

/// What a type's trace says, kept once traced: see [`traced_once`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traced {
    /// What the trace says of the type's shape.
    pub summary: TraceSummary,
    /// Whether a value of the type can name an asset, at any depth.
    pub names_assets: bool,
    /// Where a value of the type holds asset references, each with the kind it names.
    pub asset_paths: Vec<AssetPath>,
    /// What a value looks like at any place inside the type.
    pub(crate) typing: Typing,
}

impl Traced {
    /// Returns whether a value of the type can name an entity, at any depth.
    ///
    /// One not traced in full may.
    pub fn can_name_an_entity(&self) -> bool {
        !self.summary.complete || self.typing.schema().names_entities()
    }

    /// Returns whether a value of the type can hold, at any depth, an option whose content is
    /// written as an absent one is, so that `Some` is read as `None` from MessagePack.
    pub fn blurs_absence(&self) -> bool {
        self.typing.schema().blurs_absence()
    }
}

/// Returns what `T`'s trace says, traced once into `cell`.
///
/// `root_fields` names the fields of `T`, when it is a struct, by their current
/// names in order: a struct also read under older names lists more names than
/// it has fields, so its references could not be placed without them. Empty
/// for any other type. Every caller sharing `cell` passes the same names.
///
/// An incomplete trace is logged as a warning: the assets and the entities
/// `name` names are then not all known.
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
                 the assets and the entities it names are not all known"
            );
        }
        Traced {
            summary: TraceSummary::of(&schema),
            names_assets: schema.names_assets(),
            asset_paths: schema.asset_paths(root_fields),
            typing: Typing::new(schema, root_fields),
        }
    })
}
