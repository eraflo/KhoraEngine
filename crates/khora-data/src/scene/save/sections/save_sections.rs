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

//! [`SaveSections`], the sections of the game a runtime plays.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, RwLock};

use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::slot::Slot;
use super::{HeldSections, SaveSectionRegistration, SectionUnread};

/// The sections of the game a runtime plays, and what a save held of those no build registers.
///
/// Its locks are leaves, never held while a section's own is taken. Hold none of a section's
/// across a call to it.
#[derive(Default)]
pub struct SaveSections {
    slots: RwLock<Vec<Arc<dyn Slot>>>,
    /// As a save held them, by name.
    unread: Mutex<BTreeMap<String, Arc<[u8]>>>,
}

impl SaveSections {
    /// Takes every registered section to be the one `runtime` holds, inserted at its default when
    /// it holds none.
    pub fn adopt(&self, runtime: &mut Runtime) {
        let slots = self.slots();
        if !slots.is_empty() {
            // What was held of them goes back where they are from here on.
            return slots.iter().for_each(|slot| slot.adopt(runtime));
        }
        let slots = SaveSectionRegistration::all();
        let slots = slots.map(|registration| (registration.slot)(runtime));
        let slots = slots.collect();
        *self.slots.write_recovered() = slots;
    }

    /// Returns the sections as they are now.
    pub fn now(&self) -> HeldSections {
        HeldSections {
            values: self.slots().iter().map(|slot| slot.now()).collect(),
            unread: self.unread.lock_recovered().clone(),
        }
    }

    /// Returns `held` with the bytes of every registered section read, one it lacks at its default.
    ///
    /// Nothing of the game changes: [`put`](Self::put) does it.
    ///
    /// # Errors
    ///
    /// The first section that does not read.
    pub fn read(&self, held: HeldSections) -> Result<HeldSections, SectionUnread> {
        let HeldSections {
            mut values,
            mut unread,
        } = held;
        for slot in self.slots() {
            let name = slot.name();
            if let Some(bytes) = unread.remove(name) {
                let value = slot.read(&bytes).map_err(|why| SectionUnread {
                    name: name.to_owned(),
                    why,
                })?;
                values.push(value);
            } else if !values.iter().any(|value| value.name() == name) {
                values.push(slot.fresh());
            }
        }
        Ok(HeldSections { values, unread })
    }

    /// Has the sections be those of `held`.
    pub fn put(&self, held: &HeldSections) {
        held.values.iter().for_each(|value| value.put());
        *self.unread.lock_recovered() = held.unread.clone();
    }

    /// Has every section be at its default, and forgets the bytes kept of others.
    pub fn reset(&self) {
        self.slots().iter().for_each(|slot| slot.fresh().put());
        self.unread.lock_recovered().clear();
    }

    fn slots(&self) -> Vec<Arc<dyn Slot>> {
        self.slots.read_recovered().clone()
    }
}
