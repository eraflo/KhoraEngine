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

//! What a game keeps outside its world, saved and loaded with it: its sections.

mod held;
mod save_sections;
mod slot;
mod unread;

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use khora_core::sync::LockExt;
use khora_core::Runtime;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::scene::schema::{traced_once, Traced};
use slot::{slot_of, Slot};

pub use held::HeldSections;
pub use save_sections::SaveSections;
pub use unread::SectionUnread;

/// A value a game keeps outside its world, saved with it: quests, a play clock.
///
/// It holds plain values: it names an entity by its `PersistentId`, an asset by its uuid.
/// Registered with [`register_save_section!`](crate::register_save_section), it is the
/// runtime's resource `Arc<RwLock<Self>>`.
pub trait SaveSection:
    Serialize + DeserializeOwned + Clone + Default + Send + Sync + 'static
{
    /// The name a save holds it under, no other section's.
    const NAME: &'static str;
}

/// Names one [`SaveSection`] linked into the program.
pub struct SaveSectionRegistration {
    /// The name a save holds the section under.
    pub name: &'static str,
    /// Returns what the trace of the section's saved form says, traced once.
    pub traced: fn() -> &'static Traced,
    /// Returns where the section is in a runtime, inserted when it is not there.
    slot: fn(&mut Runtime) -> Arc<dyn Slot>,
}

impl SaveSectionRegistration {
    /// Returns the registration of `T`.
    pub const fn of<T: SaveSection>() -> Self {
        Self {
            name: T::NAME,
            traced: traced::<T>,
            slot: slot_of::<T>,
        }
    }

    /// Returns every registration linked into the program.
    pub fn all() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>.into_iter()
    }
}

inventory::collect!(SaveSectionRegistration);

/// Registers `$section` as the section of a game's saves called `$name`.
#[macro_export]
macro_rules! register_save_section {
    ($section:ty, $name:expr $(,)?) => {
        impl $crate::scene::SaveSection for $section {
            const NAME: &'static str = $name;
        }

        $crate::__inventory::submit! {
            $crate::scene::SaveSectionRegistration::of::<$section>()
        }
    };
}

/// Checks that each section of `registrations` can be saved, under a name of its own.
///
/// # Errors
///
/// The first name two sections share, or the first section whose saved form does not trace in
/// full, or can hold what a load would not give back: the handle of an entity or of an asset, an
/// option inside another. The message names it.
pub fn check_save_sections<'a>(
    registrations: impl IntoIterator<Item = &'a SaveSectionRegistration>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for registration in registrations {
        let name = registration.name;
        if !seen.insert(name) {
            return Err(format!("two sections of a save are called `{name}`"));
        }
        let traced = (registration.traced)();
        if let Some(refusal) = traced.summary.refusal(&format!("the section `{name}`")) {
            return Err(refusal);
        }
        let held = if traced.can_name_an_entity() {
            "an `EntityId`, which means nothing in another run: use its `PersistentId`"
        } else if traced.names_assets {
            "an `AssetRef`, which another run may not have: use the asset's uuid"
        } else if traced.blurs_absence() {
            "an option inside another, whose `Some(None)` is read as `None`: use an enum"
        } else {
            continue;
        };
        return Err(format!("the section `{name}` can hold {held}"));
    }
    Ok(())
}

/// Returns what the trace of `T`'s saved form says.
fn traced<T: SaveSection>() -> &'static Traced {
    // A static of a generic function is one for every type: each has its cell here, for good.
    static CELLS: LazyLock<Mutex<HashMap<TypeId, &'static OnceLock<Traced>>>> =
        LazyLock::new(Mutex::default);
    let mut cells = CELLS.lock_recovered();
    let cell = cells.entry(TypeId::of::<T>());
    let cell: &'static OnceLock<Traced> = cell.or_insert_with(|| Box::leak(Box::default()));
    drop(cells);
    traced_once::<T>(cell, T::NAME, &[])
}

#[cfg(test)]
mod tests;
