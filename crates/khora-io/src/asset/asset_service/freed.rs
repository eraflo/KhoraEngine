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

//! What the asset service forgets of the copies freed out of its store.

use std::any::TypeId;

use khora_core::asset::{AssetSource, AssetUUID};
use khora_data::assets::{AssetValueRegistration, Followed};

use super::AssetService;

/// The reader the service reads every kind's store arrivals as.
const ASSET_SERVICE: &str = "asset_service";

impl AssetService {
    /// Forgets each copy freed out of its store since the last call: it is
    /// neither served nor current any more.
    ///
    /// Named again, such an asset is decoded from its file. A copy gone and
    /// already back (replaced by the service itself) is kept. After a read that
    /// lost arrivals, every copy it counts current and the store lacks is
    /// forgotten. A container is closed with its last part.
    pub(crate) fn forget_freed(&mut self) {
        let mut freed: Vec<(AssetUUID, TypeId)> = Vec::new();
        for binding in inventory::iter::<AssetValueRegistration> {
            let mut followed = Followed::default();
            (binding.follow)(&self.store, ASSET_SERVICE, &mut followed);
            let value = (binding.value)();
            // A copy shed is still held: its bytes come back on a restore.
            let held = |uuid: AssetUUID| {
                (binding.holds)(&self.store, uuid) || (binding.is_shed)(&self.store, uuid)
            };
            if followed.resynced {
                freed.extend(
                    self.current
                        .iter()
                        .chain(&self.meanwhile)
                        .filter(|(uuid, of)| *of == value && !held(*uuid))
                        .copied(),
                );
            }
            freed.extend(
                followed
                    .gone
                    .into_iter()
                    .filter(|uuid| !held(*uuid))
                    .map(|uuid| (uuid, value)),
            );
        }
        if freed.is_empty() {
            return;
        }
        for key in &freed {
            self.current.remove(key);
            self.meanwhile.remove(key);
        }
        for (uuid, _) in &freed {
            if !self.engine_holds(uuid) {
                self.served.remove(uuid);
                self.containers.forget_part(uuid);
            }
            // The container a freed part came from is closed with its last part.
            let container =
                self.reader
                    .index
                    .get_metadata(uuid)
                    .and_then(|meta| match meta.default_source() {
                        Some(AssetSource::Sub { container, .. }) => Some(*container),
                        _ => None,
                    });
            if let Some(container) = container {
                if !self.container_in_use(&container) {
                    self.containers.close(&container);
                }
            }
        }
    }

    /// Returns whether `container` itself, or a part it served, is current or served meanwhile.
    fn container_in_use(&self, container: &AssetUUID) -> bool {
        self.counts_current(container)
            || (self.containers.parts(container)).any(|part| self.counts_current(part))
    }

    /// Returns whether the engine may hold a copy of `uuid`, as any type: the last
    /// good one of a changed file is held without being current.
    fn engine_holds(&self, uuid: &AssetUUID) -> bool {
        self.counts_current(uuid)
            || inventory::iter::<AssetValueRegistration>
                .into_iter()
                .any(|binding| {
                    (binding.holds)(&self.store, *uuid) || (binding.is_shed)(&self.store, *uuid)
                })
    }

    /// Returns whether a copy of `uuid`, as any type, is current or served meanwhile.
    fn counts_current(&self, uuid: &AssetUUID) -> bool {
        self.current
            .iter()
            .chain(&self.meanwhile)
            .any(|(held, _)| held == uuid)
    }
}
