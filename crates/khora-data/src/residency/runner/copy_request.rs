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

//! [`CopyRequest`]: a device copy the runner files, made off the frame by its device's kind of work.

use khora_core::asset::AssetUUID;
use khora_core::event::{Channel, Supersedes, WhenFull};
use khora_core::lane::Lease;
use khora_core::residency::ResidencyError;
use khora_core::sync::{LockExt, RwLockExt};

use super::made_copy::Outcome;
use super::{CopyDevice, MadeCopy, MadeOffFrame, MadeWith, RequestHold, ResidencyLedger};
use crate::assets::AssetStore;

/// How many copy requests wait for a device's kind of work before a new one is refused.
pub const COPY_BACKLOG: usize = 4096;

/// Makes the copy a request names, on what the device's kind of work reaches.
type MakeCopy<D> = for<'a> fn(
    &'a AssetStore,
    &<D as CopyDevice>::Reach<'a>,
    CopyRequest<D>,
) -> (MadeCopy, Option<Lease>);

/// A device copy to make off the frame on the device `D`, carrying the make of its residency.
///
/// It names the source of `uuid` at `generation`, the dependencies' device
/// copies `with` it is made on, and the residency `residency`.
pub struct CopyRequest<D: CopyDevice> {
    /// The asset the copy is made from.
    pub uuid: AssetUUID,
    /// The residency that makes it, by name.
    pub residency: &'static str,
    /// The generation of the source the copy is made from.
    pub generation: u64,
    /// The dependencies' device copies it is made on, each at its generation.
    pub with: MadeWith,
    /// The residency's make, typed by its device.
    make: MakeCopy<D>,
    /// Keeps what it is made with from being released while it is out.
    hold: Option<RequestHold>,
    /// The base copy a derived form is made on; `None` for a copy of its own.
    base: Option<AssetUUID>,
}

impl<D: CopyDevice> CopyRequest<D> {
    /// Returns the request of the copy of `uuid` at `generation`, on `with`, made by the residency `R`.
    pub fn of<R: MadeOffFrame<Device = D>>(
        uuid: AssetUUID,
        generation: u64,
        with: MadeWith,
    ) -> Self {
        Self {
            uuid,
            residency: R::NAME,
            generation,
            with,
            make: make_off_frame::<R>,
            hold: None,
            base: None,
        }
    }

    /// Returns the request of a form made on the base copy `base`, or of a copy of its own (`None`).
    pub(crate) fn on_base(mut self, base: Option<AssetUUID>) -> Self {
        self.base = base;
        self
    }

    /// Returns the request holding `hold` until it lands or is abandoned.
    pub(crate) fn held(mut self, hold: RequestHold) -> Self {
        self.hold = Some(hold);
        self
    }

    /// Makes the copy on `reach`, reading its source in `store`; returns it staged under its lease.
    ///
    /// The lease holds while the source is at the request's generation; a
    /// panic of the make is a refusal.
    pub fn make<'a>(
        self,
        store: &'a AssetStore,
        reach: &D::Reach<'a>,
    ) -> (MadeCopy, Option<Lease>) {
        (self.make)(store, reach, self)
    }

    /// Files the request on `channel`; returns `false` when the channel, full, refused it.
    pub fn file_on(self, channel: &Channel<CopyRequest<D>>) -> bool {
        // `send` says nothing of a full channel: its count of refusals does.
        let dropped = channel.dropped();
        channel.send(self);
        channel.dropped() == dropped
    }

    /// Returns the channel the runner files the copies of `D` on, holding at most [`COPY_BACKLOG`].
    ///
    /// A request filed while it is full is refused, and filed again on the runner's next run.
    pub fn channel() -> Channel<CopyRequest<D>> {
        Channel::bounded(COPY_BACKLOG, WhenFull::Reject)
    }
}

impl<D: CopyDevice> Clone for CopyRequest<D> {
    fn clone(&self) -> Self {
        Self {
            uuid: self.uuid,
            residency: self.residency,
            generation: self.generation,
            with: self.with.clone(),
            make: self.make,
            hold: self.hold.clone(),
            base: self.base,
        }
    }
}

impl<D: CopyDevice> std::fmt::Debug for CopyRequest<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopyRequest")
            .field("uuid", &self.uuid)
            .field("residency", &self.residency)
            .field("generation", &self.generation)
            .field("with", &self.with)
            .finish_non_exhaustive()
    }
}

impl<D: CopyDevice> Supersedes for CopyRequest<D> {}

/// Makes the copy `request` names on `reach`, if its source is still at the
/// request's generation; the lease holds while it stays there.
fn make_off_frame<'a, R: MadeOffFrame>(
    store: &'a AssetStore,
    reach: &<R::Device as CopyDevice>::Reach<'a>,
    request: CopyRequest<R::Device>,
) -> (MadeCopy, Option<Lease>) {
    let CopyRequest {
        uuid,
        generation,
        with,
        hold,
        base: base_uuid,
        ..
    } = request;
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let (source_uuid, form) = ledger.forms.lock_recovered().resolve(uuid);
    let sources = store.store::<R::Source>();
    let source = {
        let held = sources.read_recovered();
        (held.generation(&source_uuid) == Some(generation))
            .then(|| held.get(&source_uuid).cloned())
            .flatten()
    };
    // A derived form is made from its base copy at the generation it was filed
    // on; another one in the store makes nothing, and it is asked again.
    let base = match base_uuid {
        None => Some(None),
        Some(base_uuid) => {
            let filed_on = with
                .iter()
                .find(|(dependency, _)| *dependency == base_uuid)
                .map(|(_, generation)| *generation);
            let copies = store.store::<R::Resident>();
            let held = copies.read_recovered();
            (filed_on.is_some() && held.generation(&base_uuid) == filed_on)
                .then(|| held.get(&base_uuid).cloned())
                .flatten()
                .map(Some)
        }
    };
    let outcome = match source.zip(base) {
        Some((source, base)) => {
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut target = R::copy_target(reach, store);
                match &base {
                    Some(base) => R::derive(base, form, &mut target),
                    None => R::make(&source, form, &mut target),
                }
            }));
            match made {
                Ok(Ok(copy)) => Outcome::Made(copy),
                Ok(Err(refusal)) => Outcome::Refused(refusal),
                Err(panic) => {
                    let why = panic
                        .downcast_ref::<&str>()
                        .map(|why| (*why).to_owned())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "no message".to_owned());
                    Outcome::Refused(ResidencyError::refused(
                        R::NAME,
                        format!("making the copy panicked: {why}"),
                    ))
                }
            }
        }
        None => Outcome::NotMade,
    };
    let lease = matches!(outcome, Outcome::Made(_)).then(|| {
        Lease::new(move || sources.read_recovered().generation(&source_uuid) == Some(generation))
    });
    (
        MadeCopy::of::<R>(ledger, uuid, generation, with, outcome, hold),
        lease,
    )
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;
    use khora_core::event::{Channel, WhenFull};

    use super::CopyRequest;
    use crate::gpu::Gpu;
    use crate::residency::{MadeWith, MeshOnGpu};

    fn request() -> CopyRequest<Gpu> {
        CopyRequest::of::<MeshOnGpu>(AssetUUID::new(), 1, MadeWith::new())
    }

    #[test]
    fn file_on_says_whether_the_channel_took_the_request() {
        let channel: Channel<CopyRequest<Gpu>> = Channel::bounded(1, WhenFull::Reject);
        assert!(
            request().file_on(&channel),
            "an empty channel refused a request"
        );
        assert!(
            !request().file_on(&channel),
            "a full channel took a request"
        );
        assert_eq!(channel.len(), 1);
    }
}
