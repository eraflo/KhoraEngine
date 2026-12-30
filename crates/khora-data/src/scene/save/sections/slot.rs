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

//! [`Slot`], where the value of one section is, whatever its type.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, RwLock};

use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::held::Held;
use super::SaveSection;
use crate::scene::zone::said;

/// Where the value of one section is.
///
/// Its lock is the game's: each call takes it for a clone or a swap, and holds no other.
pub(super) trait Slot: Send + Sync {
    fn name(&self) -> &'static str;

    /// Has the section be the one `runtime` holds, inserted at its default when it holds none.
    fn adopt(&self, runtime: &mut Runtime);

    /// Returns the value as it is now.
    fn now(&self) -> Arc<dyn Held>;

    /// Returns the value a game starts with.
    fn fresh(&self) -> Arc<dyn Held>;

    /// Returns the value `bytes` hold, or why they hold none.
    fn read(&self, bytes: &[u8]) -> Result<Arc<dyn Held>, String>;
}

/// Returns the slot of the section `T`, the one `runtime` holds.
pub(super) fn slot_of<T: SaveSection>(runtime: &mut Runtime) -> Arc<dyn Slot> {
    let slot = InRuntime(Arc::<Place<T>>::default());
    slot.adopt(runtime);
    Arc::new(slot)
}

/// The value a runtime holds, which another may take the place of.
type Place<T> = Mutex<Arc<RwLock<T>>>;

/// The slot of a section, its place shared with the values held of it.
struct InRuntime<T>(Arc<Place<T>>);

impl<T: SaveSection> InRuntime<T> {
    fn holding(&self, value: T) -> Arc<dyn Held> {
        let place = Arc::clone(&self.0);
        Arc::new(Moment { place, value })
    }
}

impl<T: SaveSection> Slot for InRuntime<T> {
    fn name(&self) -> &'static str {
        T::NAME
    }

    fn adopt(&self, runtime: &mut Runtime) {
        let there = runtime.resources.get::<Arc<RwLock<T>>>().cloned();
        let there = there.unwrap_or_else(|| {
            let made = Arc::<RwLock<T>>::default();
            runtime.resources.insert(Arc::clone(&made));
            made
        });
        *self.0.lock_recovered() = there;
    }

    fn now(&self) -> Arc<dyn Held> {
        let there = Arc::clone(&self.0.lock_recovered());
        let value = there.read_recovered().clone();
        self.holding(value)
    }

    fn fresh(&self) -> Arc<dyn Held> {
        self.holding(T::default())
    }

    fn read(&self, bytes: &[u8]) -> Result<Arc<dyn Held>, String> {
        let value = of_the_game(|| rmp_serde::from_slice(bytes))?;
        Ok(self.holding(value))
    }
}

/// The value a section had, and where it goes back.
struct Moment<T> {
    place: Arc<Place<T>>,
    value: T,
}

impl<T: SaveSection> Held for Moment<T> {
    fn name(&self) -> &'static str {
        T::NAME
    }

    fn to_bytes(&self) -> Result<Vec<u8>, String> {
        // By name: a field added since a save is told apart from the others.
        of_the_game(|| rmp_serde::to_vec_named(&self.value))
    }

    fn put(&self) {
        let value = self.value.clone();
        let there = Arc::clone(&self.place.lock_recovered());
        let former = std::mem::replace(&mut *there.write_recovered(), value);
        // A whole value is there now, whoever panicked over the one before.
        there.clear_poison();
        // Dropped past the lock: it is the game's own code.
        drop(former);
    }
}

/// Returns what `code`, a game's own, gives, or what its error or its panic says.
fn of_the_game<T, E: std::fmt::Display>(code: impl FnOnce() -> Result<T, E>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(code)) {
        Ok(done) => done.map_err(|error| error.to_string()),
        Err(panic) => Err(said(&*panic)),
    }
}
