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

//! [`MadeFrom`]: what each device copy of one residency was made from.

use std::collections::{HashMap, HashSet};

use std::marker::PhantomData;

use khora_core::asset::AssetUUID;
use khora_core::residency::Residency;

/// The dependencies of one copy, each with the generation of the device copy it was made from.
pub type MadeWith = Vec<(AssetUUID, u64)>;

/// One copy on the device: the generations of the source and of the dependencies' copies it was made from.
struct Made {
    source: u64,
    with: MadeWith,
}

/// What each device copy of the residency `R` was made from, and which wait.
///
/// A copy is current while its source and each dependency's device copy are
/// the ones it was made from, compared by the generation their store gave
/// them, never given twice. It holds no handle, so it keeps no copy alive. A
/// copy waits while a dependency has no device copy, and is woken when one arrives.
pub struct MadeFrom<R: Residency> {
    made: HashMap<AssetUUID, Made>,
    /// The copies waiting for a dependency's device copy.
    waiting: HashSet<AssetUUID>,
    /// The dependencies of each copy, made or waiting.
    links: HashMap<AssetUUID, Vec<AssetUUID>>,
    /// The copies, made or waiting, each dependency is linked to.
    dependents: HashMap<AssetUUID, HashSet<AssetUUID>>,
    /// The copies the device refused, tried again on the next run.
    refused: HashSet<AssetUUID>,
    residency: PhantomData<fn() -> R>,
}

impl<R: Residency> Default for MadeFrom<R> {
    fn default() -> Self {
        Self {
            made: HashMap::new(),
            waiting: HashSet::new(),
            links: HashMap::new(),
            dependents: HashMap::new(),
            refused: HashSet::new(),
            residency: PhantomData,
        }
    }
}

impl<R: Residency> MadeFrom<R> {
    /// Returns whether the copy of `uuid` was made from the source generation `source` and from `with`.
    pub fn is_current(&self, uuid: &AssetUUID, source: u64, with: &MadeWith) -> bool {
        self.made
            .get(uuid)
            .is_some_and(|made| made.source == source && made.with == *with)
    }

    /// Records that the copy of `uuid` was made from the source generation `source` and from `with`.
    pub fn made(&mut self, uuid: AssetUUID, source: u64, with: MadeWith) {
        self.waiting.remove(&uuid);
        self.link(
            uuid,
            with.iter().map(|(dependency, _)| *dependency).collect(),
        );
        self.made.insert(uuid, Made { source, with });
    }

    /// Records that `uuid` waits for a device copy of some of `dependencies`.
    pub fn wait(&mut self, uuid: AssetUUID, dependencies: Vec<AssetUUID>) {
        self.made.remove(&uuid);
        self.waiting.insert(uuid);
        self.link(uuid, dependencies);
    }

    /// Forgets every record of `uuid`: its copy, its wait, its links.
    pub fn forget(&mut self, uuid: &AssetUUID) {
        self.made.remove(uuid);
        self.waiting.remove(uuid);
        self.refused.remove(uuid);
        self.unlink(uuid);
    }

    /// Forgets what the copy of `uuid` was made from, keeping its links: it is made again.
    pub(crate) fn forget_copy(&mut self, uuid: &AssetUUID) {
        self.made.remove(uuid);
    }

    /// Records that the device refused the copy of `uuid`.
    pub fn refuse(&mut self, uuid: AssetUUID) {
        self.refused.insert(uuid);
    }

    /// Takes the copies the device refused since the last call.
    pub fn take_refused(&mut self) -> HashSet<AssetUUID> {
        std::mem::take(&mut self.refused)
    }

    /// Returns the copies, made or waiting, linked to the dependency `uuid`.
    pub(crate) fn dependents_of(&self, uuid: &AssetUUID) -> impl Iterator<Item = AssetUUID> + '_ {
        self.dependents.get(uuid).into_iter().flatten().copied()
    }

    /// Returns whether the copy of `uuid` waits for a dependency's device copy.
    pub fn is_waiting(&self, uuid: &AssetUUID) -> bool {
        self.waiting.contains(uuid)
    }

    /// Returns whether a copy, made or waiting, depends on `uuid`.
    pub fn depends_on(&self, uuid: &AssetUUID) -> bool {
        self.dependents.contains_key(uuid)
    }

    /// Returns whether a copy was made with the device copy of `dependency` at `generation`.
    ///
    /// A waiting copy was made with nothing.
    pub fn made_with(&self, dependency: &AssetUUID, generation: u64) -> bool {
        self.made
            .values()
            .any(|made| made.with.contains(&(*dependency, generation)))
    }

    /// Returns the source generation the copy of `uuid` was made from, if it was made.
    pub(crate) fn source_of(&self, uuid: &AssetUUID) -> Option<u64> {
        self.made.get(uuid).map(|made| made.source)
    }

    /// Returns the dependencies' copies the copy of `uuid` was made with, if it was made.
    pub(crate) fn with_of(&self, uuid: &AssetUUID) -> Option<MadeWith> {
        self.made.get(uuid).map(|made| made.with.clone())
    }

    /// Returns the dependencies' copies each copy recorded made was made with.
    #[cfg(test)]
    pub(crate) fn every_with(&self) -> impl Iterator<Item = &MadeWith> + '_ {
        self.made.values().map(|made| &made.with)
    }

    /// Returns every uuid with a record: made, waiting or refused.
    pub fn known(&self) -> impl Iterator<Item = AssetUUID> + '_ {
        self.made
            .keys()
            .chain(&self.waiting)
            .chain(&self.refused)
            .copied()
    }

    /// Returns every uuid that waits or was refused, made or not.
    pub fn pending(&self) -> impl Iterator<Item = AssetUUID> + '_ {
        self.waiting.iter().chain(&self.refused).copied()
    }

    /// Returns every copy waiting or linked to a dependency.
    pub(crate) fn linked(&self) -> impl Iterator<Item = AssetUUID> + '_ {
        self.links.keys().copied()
    }

    fn link(&mut self, uuid: AssetUUID, dependencies: Vec<AssetUUID>) {
        if self.links.get(&uuid) == Some(&dependencies) {
            return;
        }
        self.unlink(&uuid);
        if dependencies.is_empty() {
            return;
        }
        for dependency in &dependencies {
            self.dependents.entry(*dependency).or_default().insert(uuid);
        }
        self.links.insert(uuid, dependencies);
    }

    fn unlink(&mut self, uuid: &AssetUUID) {
        for dependency in self.links.remove(uuid).into_iter().flatten() {
            if let Some(dependents) = self.dependents.get_mut(&dependency) {
                dependents.remove(uuid);
                if dependents.is_empty() {
                    self.dependents.remove(&dependency);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;

    use super::MadeFrom;
    use crate::residency::MeshOnGpu;

    #[test]
    fn take_refused_hands_over_each_refused_copy_once() {
        let mut made = MadeFrom::<MeshOnGpu>::default();
        let uuid = AssetUUID::new();
        made.refuse(uuid);

        assert_eq!(
            made.take_refused().into_iter().collect::<Vec<_>>(),
            vec![uuid]
        );
        assert!(made.take_refused().is_empty(), "taken once");
    }
}
