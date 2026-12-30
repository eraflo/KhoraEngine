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

//! [`HeldSections`], the sections of a game as they were at one moment.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::scene::{SaveError, SaveFile};

/// The sections of a game as they were at one moment: values, and the bytes of those no
/// registered one reads.
#[derive(Clone, Default)]
pub struct HeldSections {
    pub(super) values: Vec<Arc<dyn Held>>,
    pub(super) unread: BTreeMap<String, Arc<[u8]>>,
}

impl HeldSections {
    /// Returns the sections `file` holds, none of them read.
    pub fn of_file(file: &SaveFile) -> Self {
        let sections = file.sections.iter();
        let unread = sections.map(|(name, bytes)| (name.clone(), Arc::from(&**bytes)));
        Self {
            values: Vec::new(),
            unread: unread.collect(),
        }
    }

    /// Returns each section as a save holds it, by its name.
    ///
    /// # Errors
    ///
    /// [`SaveError::Section`] for the first that cannot be written.
    pub fn to_bytes(&self) -> Result<BTreeMap<String, Vec<u8>>, SaveError> {
        let unread = self.unread.iter();
        let unread = unread.map(|(name, bytes)| Ok((name.clone(), bytes.to_vec())));
        let values = self.values.iter().map(|held| {
            let name = held.name().to_owned();
            match held.to_bytes() {
                Ok(bytes) => Ok((name, bytes)),
                Err(why) => Err(SaveError::Section { name, why }),
            }
        });
        unread.chain(values).collect()
    }
}

impl std::fmt::Debug for HeldSections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = self.values.iter().map(|held| held.name());
        f.debug_struct("HeldSections")
            .field("values", &names.collect::<Vec<_>>())
            .field("unread", &self.unread.keys())
            .finish()
    }
}

/// The value of one section at one moment.
pub(super) trait Held: Send + Sync {
    fn name(&self) -> &'static str;

    /// Returns the value as a save holds it, or why it cannot be written.
    fn to_bytes(&self) -> Result<Vec<u8>, String>;

    /// Has the section be this value again.
    fn put(&self);
}
