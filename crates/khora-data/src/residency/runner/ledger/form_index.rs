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

//! [`FormIndex`]: which source and form each copy of a residency is made in.

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::residency::{Form, Residency};

/// The source and form of each copy of `R` made in a form other than its base,
/// and the copies of each source.
///
/// A copy in the base form is kept under its source's uuid and is not listed.
pub struct FormIndex<R: Residency> {
    of_copy: HashMap<AssetUUID, (AssetUUID, R::Form)>,
    of_source: HashMap<AssetUUID, HashSet<AssetUUID>>,
}

impl<R: Residency> Default for FormIndex<R> {
    fn default() -> Self {
        Self {
            of_copy: HashMap::new(),
            of_source: HashMap::new(),
        }
    }
}

impl<R: Residency> FormIndex<R> {
    /// Returns the uuid of the copy of `source` in `form`, listing it.
    pub fn insert(&mut self, source: AssetUUID, form: R::Form) -> AssetUUID {
        let copy = AssetUUID::form_of(source, form.label());
        if form != <R::Form as Form>::BASE {
            self.of_copy.insert(copy, (source, form));
            self.of_source.entry(source).or_default().insert(copy);
        }
        copy
    }

    /// Returns the source and form of `copy`: a copy not listed is its source's base form.
    pub fn resolve(&self, copy: AssetUUID) -> (AssetUUID, R::Form) {
        self.of_copy
            .get(&copy)
            .copied()
            .unwrap_or((copy, <R::Form as Form>::BASE))
    }

    /// Returns the copies of `source` in a form other than its base.
    pub fn copies_of(&self, source: AssetUUID) -> Vec<AssetUUID> {
        self.of_source
            .get(&source)
            .map(|copies| copies.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Returns every copy listed.
    pub fn every_copy(&self) -> Vec<AssetUUID> {
        self.of_copy.keys().copied().collect()
    }

    /// Stops listing `copy`.
    pub fn forget(&mut self, copy: AssetUUID) {
        let Some((source, _)) = self.of_copy.remove(&copy) else {
            return;
        };
        if let Some(copies) = self.of_source.get_mut(&source) {
            copies.remove(&copy);
            if copies.is_empty() {
                self.of_source.remove(&source);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;
    use khora_core::residency::Form;

    use super::FormIndex;
    use crate::residency::MeshOnGpu;

    #[test]
    fn a_base_form_copy_is_its_source_and_is_not_listed() {
        let mut index = FormIndex::<MeshOnGpu>::default();
        let source = AssetUUID::new();
        assert_eq!(index.insert(source, <() as Form>::BASE), source);
        assert_eq!(index.resolve(source), (source, ()));
        assert!(index.copies_of(source).is_empty());
        assert!(index.every_copy().is_empty());
        index.forget(source);
        assert_eq!(index.resolve(source), (source, ()));
    }
}
