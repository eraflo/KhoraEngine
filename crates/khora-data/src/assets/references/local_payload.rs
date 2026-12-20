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

//! [`LocalPayload`], a local source as bytes, kept to build its value again.

use khora_core::asset::{AssetKind, AssetUUID};

use crate::assets::{AssetStore, LocalSourceRegistration};

/// A local source a reference carries, as the bytes its kind's registration builds from.
///
/// Kept by whoever must build the value again with no reference at hand: a
/// pin keeps the sources of the references it pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalPayload {
    /// The uuid the value is stored under: its content's.
    pub(crate) uuid: AssetUUID,
    /// The kind of the value.
    pub(crate) kind: AssetKind,
    /// The variant naming the source in the reference's saved form.
    pub(crate) variant: &'static str,
    /// The source's positional bytes.
    pub(crate) bytes: Vec<u8>,
}

impl LocalPayload {
    /// Builds the value into `store`, restoring it under its generation when it is shed.
    ///
    /// # Errors
    /// When no local source of the variant is registered, or the bytes do not build.
    pub(crate) fn build(&self, store: &AssetStore) -> Result<(), String> {
        let registration = LocalSourceRegistration::named(self.kind, self.variant)
            .ok_or_else(|| format!("no `{}` {} source is registered", self.variant, self.kind))?;
        (registration.publish)(&self.bytes, store)
    }
}
