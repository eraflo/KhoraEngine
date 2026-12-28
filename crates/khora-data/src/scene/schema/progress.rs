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

//! [`Progress`], what a schema trace knows of one enum's variants.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use super::Payload;

/// One enum's variants, and what is known of each.
pub(super) struct Progress {
    /// The names the enum is read under, its variants' older ones included.
    pub(super) variants: &'static [&'static str],
    /// Each variant's payload once traced; as many as there are names until
    /// [`Self::end_at`] says how many variants there are.
    pub(super) payloads: Vec<Option<Payload>>,
    /// Variants whose payload recursed with no way to end.
    pub(super) failed: HashSet<usize>,
    /// Failed variants tried again once another variant was known to end.
    pub(super) retried: HashSet<usize>,
    /// Variants whose payload refused every placeholder.
    pub(super) refused: HashSet<usize>,
    /// What each variant, asked for by its place, was identified as.
    identified: Vec<Option<u64>>,
    /// The variant each name is of, in the names' order, as far as asked; `None` for a
    /// name the enum lists and does not read.
    pub(super) owners: Vec<Option<usize>>,
}

impl Progress {
    pub(super) fn new(variants: &'static [&'static str]) -> Self {
        Self {
            variants,
            payloads: vec![None; variants.len()],
            failed: HashSet::new(),
            retried: HashSet::new(),
            refused: HashSet::new(),
            identified: vec![None; variants.len()],
            owners: Vec::new(),
        }
    }

    /// Notes that the variant `index` was identified as `variant`, and returns whether the
    /// enum has one there.
    ///
    /// One with a variant for the names it does not know answers it past its last. An
    /// identifier that tells no two variants apart says nothing.
    pub(super) fn identify<T>(&mut self, index: usize, variant: &T) -> bool {
        let variant = token(variant);
        let Some((before, rest)) = self.identified.split_at_mut_checked(index) else {
            return true;
        };
        let is_last = before.last() == Some(&Some(variant));
        if is_last && before.iter().flatten().any(|known| *known != variant) {
            return false;
        }
        if let Some(known) = rest.first_mut() {
            *known = Some(variant);
        }
        true
    }

    /// Returns the next name to ask the variant of: only an enum with more names than
    /// variants is asked, the others pairing up in order.
    pub(super) fn unowned_name(&self) -> Option<&'static str> {
        let has_older = self.payloads.len() < self.variants.len();
        let next = self.variants.get(self.owners.len()).copied();
        next.filter(|_| has_older)
    }

    /// Notes that the name last asked was identified as `variant`, `None` when refused.
    pub(super) fn own<T>(&mut self, variant: Option<&T>) {
        let variant = variant.map(token);
        let owner = variant.and_then(|variant| {
            let mut identified = self.identified.iter();
            identified.position(|known| *known == Some(variant))
        });
        self.owners.push(owner);
    }

    /// Returns whether a run can still learn something of the enum.
    pub(super) fn is_pending(&self) -> bool {
        self.next_untraced().is_some() || self.unowned_name().is_some()
    }

    /// Returns each variant's names, its older ones included, in the order listed.
    pub(super) fn names(&self) -> Vec<Vec<&'static str>> {
        let mut names = vec![Vec::new(); self.payloads.len()];
        for (at, name) in self.variants.iter().enumerate() {
            let owner = match self.payloads.len() == self.variants.len() {
                true => Some(at),
                false => self.owners.get(at).copied().flatten(),
            };
            if let Some(of) = owner.and_then(|owner| names.get_mut(owner)) {
                of.push(*name);
            }
        }
        names
    }

    /// Notes that the enum has `count` variants, fewer than its names.
    pub(super) fn end_at(&mut self, count: usize) {
        self.payloads.truncate(count);
    }

    /// Returns a variant traced to the end: one an enum met inside itself can take.
    pub(super) fn ending(&self) -> Option<usize> {
        self.payloads.iter().position(Option::is_some)
    }

    /// Returns the next variant no run has traced yet, if one is worth a try.
    pub(super) fn next_untraced(&self) -> Option<usize> {
        let untraced =
            |index: &usize| self.payloads[*index].is_none() && !self.refused.contains(index);
        (0..self.payloads.len())
            .filter(untraced)
            .find(|index| !self.failed.contains(index))
            .or_else(|| {
                self.ending()?;
                (0..self.payloads.len())
                    .filter(untraced)
                    .find(|index| !self.retried.contains(index))
            })
    }
}

/// Returns what tells `variant`, an identified variant, from the enum's others.
///
/// Its type is private to the serde implementation, which names one variant of it for
/// each of the enum's: which one is all there is to know.
fn token<T>(variant: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    std::mem::discriminant(variant).hash(&mut hasher);
    hasher.finish()
}
