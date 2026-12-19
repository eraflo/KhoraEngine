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

//! [`MadeMissing`]: the values made in code a reference names and the store does not hold.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetKind, AssetUUID};
use khora_core::problems::{Problem, ProblemSeverity, ProblemSource, Problems};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::assets::{AssetValueRegistration, SharedNamedIndex};
use khora_data::ecs::World;
use khora_data::AssetStore;

/// The made values a reference names and the asset store does not hold.
///
/// Each is reported once to the runtime's [`Problems`], under
/// [`ProblemSource::References`]. A made value has no file: nothing can read it again, so it is never asked
/// for. Kept in the asset store's ledgers, beside what it is about.
#[derive(Default)]
pub(super) struct MadeMissing {
    missing: Mutex<BTreeMap<AssetUUID, AssetKind>>,
    /// Whether the last report listed a value, so the next empty one clears it.
    reported: AtomicBool,
}

impl MadeMissing {
    /// Notes that a reference names the made value `uuid` of `kind`, which the store
    /// does not hold; warns the first time.
    pub(super) fn named(&self, uuid: AssetUUID, kind: AssetKind) {
        let added = self.missing.lock_recovered().insert(uuid, kind).is_none();
        if added {
            log::warn!(
                "asset_resolver: a {kind} made in code ({uuid}) the asset store does not hold is \
                 named; nothing shows it"
            );
        }
    }

    /// Drops what `store` holds again, and what nothing names; reports the rest.
    ///
    /// While a value is missing, every run reads what the world names to know
    /// whether it is still named: a despawn or a reference rewritten away
    /// leaves no trace a changed reference would show.
    pub(super) fn settle(&self, world: &World, runtime: &Runtime, store: &AssetStore) {
        let missing: Vec<(AssetUUID, AssetKind)> = {
            let mut missing = self.missing.lock_recovered();
            if missing.is_empty() && !self.reported.load(Ordering::Relaxed) {
                return;
            }
            if !missing.is_empty() {
                let named = store
                    .ledger::<SharedNamedIndex>()
                    .named(world, runtime, store);
                missing.retain(|uuid, kind| {
                    let held = AssetValueRegistration::of_kind(*kind)
                        .is_some_and(|binding| (binding.holds)(store, *uuid));
                    !held && named.names(*uuid, *kind)
                });
            }
            missing.iter().map(|(uuid, kind)| (*uuid, *kind)).collect()
        };
        self.reported.store(!missing.is_empty(), Ordering::Relaxed);
        let Some(problems) = runtime.resources.get::<Arc<Problems>>() else {
            return;
        };
        let reported = missing
            .into_iter()
            .map(|(uuid, kind)| Problem {
                note: Some(
                    "a value made in code has no file to read it again from: make it again, or \
                     name another"
                        .to_owned(),
                ),
                ..Problem::new(
                    ProblemSeverity::Warning,
                    format!("a {kind} made in code ({uuid}) is named, but the asset store does not hold it"),
                )
            })
            .collect();
        problems.report(ProblemSource::References, reported);
    }
}
