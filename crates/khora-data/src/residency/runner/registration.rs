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

//! [`ResidencyRegistration`]: a residency, as the runner and the eviction reach it without its type.

use khora_core::asset::{Asset, AssetHandle, AssetKind, AssetUUID};
use khora_core::residency::Residency;
use khora_core::sync::{LockExt, RwLockExt};

use super::residency_copies::{Of, OffTheFrame, OnTheFrame};
use super::{MadeOffFrame, MadeWith, ResidencyCopies, ResidencyLedger, Superseded, Wanted};
use crate::assets::AssetStore;

/// A residency, registered by [`register_residency!`](crate::register_residency).
pub struct ResidencyRegistration {
    /// The residency's name: its `DataSystem`'s.
    pub name: &'static str,
    /// The kind of asset it makes copies of.
    pub source_kind: AssetKind,
    /// Which sources it makes a copy of.
    pub wanted: Wanted,
    /// The residencies it runs after: those its sources' dependencies are made by.
    pub after: &'static [&'static str],
    /// Its copies and ledger in the asset store, reached without its type.
    pub copies: &'static dyn ResidencyCopies,
}

inventory::collect!(ResidencyRegistration);

impl ResidencyRegistration {
    /// Returns the registration of `R`, making copies of what `wanted` says, after `after`.
    pub const fn of<R: Residency>(wanted: Wanted, after: &'static [&'static str]) -> Self {
        Self {
            name: R::NAME,
            source_kind: <R::Source as Asset>::KIND,
            wanted,
            after,
            copies: Of::<R, OnTheFrame>::COPIES,
        }
    }

    /// Returns the registration of `R`, made off the frame, chaining its copies in its device's passes.
    pub const fn of_off_frame<R: MadeOffFrame>(
        wanted: Wanted,
        after: &'static [&'static str],
    ) -> Self {
        Self {
            copies: Of::<R, OffTheFrame>::COPIES,
            ..Self::of::<R>(wanted, after)
        }
    }

    /// Returns every registered residency, each after those it runs after.
    pub fn in_order() -> Vec<&'static Self> {
        let mut order: Vec<&'static Self> = Vec::new();
        let mut left: Vec<&'static Self> = inventory::iter::<Self>.into_iter().collect();
        left.sort_by_key(|registration| registration.name);
        while !left.is_empty() {
            let before = left.len();
            left.retain(|registration| {
                let ready = registration
                    .after
                    .iter()
                    .all(|name| order.iter().any(|placed| placed.name == *name) || !left_has(name));
                if ready {
                    order.push(registration);
                }
                !ready
            });
            if left.len() == before {
                // A cycle of `after`: the rest keep their name order.
                order.append(&mut left);
            }
        }
        order
    }

    /// Returns the registration named `name`.
    pub fn named(name: &str) -> Option<&'static Self> {
        inventory::iter::<Self>
            .into_iter()
            .find(|registration| registration.name == name)
    }

    /// Returns the residency that makes the copies other residencies depend on, for `kind`.
    pub fn dependency_of_kind(kind: AssetKind) -> Option<&'static Self> {
        inventory::iter::<Self>.into_iter().find(|registration| {
            registration.wanted == Wanted::Dependency && registration.source_kind == kind
        })
    }

    /// Returns the residencies whose copies may depend on another's: every one.
    ///
    /// What a copy depends on is what its residency `needs`, whatever `after`
    /// says: `after` only orders the runs. A residency depends on itself when
    /// one of its forms is derived from another form of the same source.
    pub fn dependents() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>.into_iter()
    }

    /// Returns the residencies whose copies may be made on this one's.
    ///
    /// Another residency's copies are made only on a `Dependency` residency's,
    /// the one making their kind ([`dependency_of_kind`](Self::dependency_of_kind)):
    /// a copy of another residency under the same uuid (a UI image of a
    /// texture a material binds) is not what they are made on. A residency's
    /// own copies may be made on it, as a derived form on its base.
    pub fn depending_on(&self) -> impl Iterator<Item = &'static Self> + '_ {
        Self::dependents().filter(move |dependent| {
            self.wanted == Wanted::Dependency || dependent.name == self.name
        })
    }

    /// Returns whether a residency depending on this one wants the copy of `uuid`.
    pub fn wanted_as_dependency(&self, store: &AssetStore, uuid: AssetUUID) -> bool {
        self.depending_on()
            .any(|dependent| dependent.copies.depends_on(store, uuid))
    }
}

/// Returns whether a registered residency is named `name`.
fn left_has(name: &str) -> bool {
    ResidencyRegistration::named(name).is_some()
}

/// Takes the copy of `uuid` out of the store, released at the next maintenance.
///
/// Every copy made on it is retired with it, at once: none is left bound to a
/// copy the maintenance releases, whether or not its residency runs this frame.
pub(super) fn retire_copy<R: Residency>(store: &AssetStore, uuid: AssetUUID) {
    let stale = store.store::<R::Resident>().write_recovered().remove(&uuid);
    if let Some(stale) = stale {
        retire_taken::<R>(store, uuid, stale);
    }
}

/// Stores `copy` as the copy of `uuid`, made from its source at `generation` with `with`; returns the generation it landed with.
///
/// The copy it replaces is superseded, not retired: the copies made with it
/// stay in the store, bound to it, until they are made again, which its
/// replacement's arrival asks.
pub(super) fn replace_copy<R: Residency>(
    store: &AssetStore,
    uuid: AssetUUID,
    copy: AssetHandle<R::Resident>,
    generation: u64,
    with: MadeWith,
) -> u64 {
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let (stale, landed) = {
        let copies = store.store::<R::Resident>();
        let mut copies = copies.write_recovered();
        let stale_generation = copies.generation(&uuid);
        let stale = copies.remove(&uuid);
        copies.insert(uuid, copy);
        (
            stale.zip(stale_generation),
            copies.generation(&uuid).unwrap_or_default(),
        )
    };
    ledger.failing.lock_recovered().remove(&uuid);
    let mut made = ledger.made.lock_recovered();
    if let Some((stale, stale_generation)) = stale {
        let stale_with = made.with_of(&uuid).unwrap_or_default();
        ledger.superseded.lock_recovered().push(Superseded {
            uuid,
            generation: stale_generation,
            copy: stale,
            with: stale_with,
        });
    }
    made.made(uuid, generation, with);
    landed
}

/// Queues `stale`, the copy of `uuid` just taken out of the store, and retires the copies made on it.
pub(super) fn retire_taken<R: Residency>(
    store: &AssetStore,
    uuid: AssetUUID,
    stale: AssetHandle<R::Resident>,
) {
    store
        .ledger::<ResidencyLedger<R>>()
        .retired
        .lock_recovered()
        .push(stale);
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return;
    };
    for dependent in registration.depending_on() {
        dependent.copies.unbind(store, uuid);
    }
}

/// Wakes every copy linked to the copy of `uuid`, whose make the device refused.
///
/// A copy waiting for that copy to be made again is made on the one held: a
/// refusal brings no arrival to wake it.
pub(super) fn wake_dependents<R: Residency>(store: &AssetStore, uuid: AssetUUID) {
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return;
    };
    for dependent in registration.depending_on() {
        dependent.copies.wake(store, uuid);
    }
}

#[cfg(test)]
mod tests {
    use super::ResidencyRegistration;
    use crate::residency::{ImageOnGpu, MaterialOnGpu, MeshOnGpu, TextureOnGpu, Wanted};
    use khora_core::residency::Residency;

    /// The names of the residencies whose copies may be made on `name`'s.
    fn depending_on(name: &str) -> Vec<&'static str> {
        let registration = ResidencyRegistration::named(name).expect("a registered residency");
        registration
            .depending_on()
            .map(|dependent| dependent.name)
            .collect()
    }

    /// **Only a `Dependency` residency has other residencies made on it**;
    /// every residency may have its own copies made on it.
    #[test]
    fn depending_on_reaches_others_only_from_a_dependency_residency() {
        let on_textures = depending_on(TextureOnGpu::NAME);
        assert!(on_textures.contains(&MaterialOnGpu::NAME));
        assert!(
            on_textures.contains(&TextureOnGpu::NAME),
            "its derived forms"
        );

        assert_eq!(
            depending_on(ImageOnGpu::NAME),
            vec![ImageOnGpu::NAME],
            "a UI image sharing a texture's uuid has no material made on it"
        );
        assert_eq!(depending_on(MeshOnGpu::NAME), vec![MeshOnGpu::NAME]);
    }

    #[test]
    fn of_off_frame_registers_the_residency_of_does() {
        let off_frame = ResidencyRegistration::of_off_frame::<MeshOnGpu>(Wanted::Named, &[]);
        let on_frame = ResidencyRegistration::of::<MeshOnGpu>(Wanted::Named, &[]);
        assert_eq!(off_frame.name, on_frame.name);
        assert_eq!(off_frame.source_kind, on_frame.source_kind);
        assert_eq!(off_frame.wanted, on_frame.wanted);
    }
}
