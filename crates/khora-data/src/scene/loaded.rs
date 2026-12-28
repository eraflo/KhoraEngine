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

//! A component a load reads, whichever way it was declared.

use std::sync::Arc;

use super::component_registration::ComponentRegistration;
use super::declared::DeclaredLoad;
use crate::ecs::ComponentKey;

/// A component a load reads: a Rust one, through its registration, or one
/// declared while the engine runs, through the file's declaration.
#[derive(Clone)]
pub(super) enum Loaded {
    /// A Rust component.
    Rust(&'static ComponentRegistration),
    /// A component declared while the engine runs.
    Declared(Arc<DeclaredLoad>),
}

impl Loaded {
    /// Returns its name.
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Rust(reg) => reg.type_name,
            Self::Declared(load) => &load.name,
        }
    }

    /// Returns its key in the world's pages.
    pub(super) fn key(&self) -> ComponentKey {
        match self {
            Self::Rust(reg) => ComponentKey::Rust(reg.type_id),
            Self::Declared(load) => load.key,
        }
    }

    /// Returns whether this world keeps the declared component in another domain than the file did.
    ///
    /// Its values leave the page: each joins its entity's row of the world's
    /// domain once the pages are placed.
    pub(super) fn changes_domain(&self) -> bool {
        match self {
            Self::Rust(_) => false,
            Self::Declared(load) => load.domain != load.file_domain,
        }
    }
}
