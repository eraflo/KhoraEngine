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

//! The asset service: assets loaded on demand through the VFS, the IO and the decoders.
//!
//! See the book: concepts/assets.md, "The pipeline".

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Context, Result};
use khora_core::asset::{AssetHandle, AssetSource, AssetUUID, DecodeRequest, NamedAsset, Stored};
use khora_core::event::{Channel, WhenFull};
use khora_core::sync::{LockExt, RwLockExt};
use khora_data::assets::{AssetStore, AssetValueRegistration, InsertFn};
use khora_telemetry::MetricsRegistry;

use super::change::{AssetChanged, CHANGE_BACKLOG};
use super::decoder_registry::DecoderRegistry;
use super::file::FileLoader;
use super::generations::Generations;
use super::io::AssetIo;
use super::manifest::PackManifest;
use super::reader::AssetReader;
use crate::asset::AssetIndex;

mod invalidation;
mod sub_assets;

/// How many decode requests wait for the `loading` family; past it, a request
/// is refused and asked for again on a later frame.
pub(super) const REQUEST_BACKLOG: usize = 4096;

/// The asset service: assets decoded by UUID, on demand, into the engine's store.
///
/// The [`AssetStore`] is its cache: a decoded value lands there and nowhere
/// else, and the service keeps only which copies it decoded. A service, not an
/// agent: loading has no strategy to negotiate.
pub struct AssetService {
    /// What decoding reads, shared with whoever decodes off this service's lock.
    ///
    /// Replaced, never changed in place, while a reader is out.
    pub(super) reader: Arc<AssetReader>,
    /// The store decoded values land in: the engine's once given, its own until then.
    pub(super) store: AssetStore,
    /// The copies in `store`, by asset and type, this service decoded and
    /// whose files did not change since: what it serves as ready.
    ///
    /// A copy the store holds and this set lacks is another service's, or the
    /// last good copy of a changed file: it is decoded again.
    pub(super) current: HashSet<(AssetUUID, TypeId)>,
    pub(super) load_count: usize,
    /// Each opened container by its file's uuid, shared by its extracted sub-assets.
    opened: HashMap<AssetUUID, Arc<dyn Any + Send + Sync>>,
    /// Every sub-asset ever served from each container, by the container file's uuid.
    ///
    /// Never emptied: invalidating the container announces each, even one a new
    /// index dropped or whose container failed to reload.
    pub(super) served_subs: HashMap<AssetUUID, HashSet<AssetUUID>>,
    /// Every asset [`load`](Self::load) ever decoded: the engine may hold a copy.
    pub(super) served: HashSet<AssetUUID>,
    /// The assets whose bytes changed, for the engine to replace its copies.
    changes: Channel<AssetChanged>,
    /// Set when `changes` dropped an announcement it had no room for.
    changes_lost: AtomicBool,
    /// What the services this one replaced served and it has not served since.
    ///
    /// The engine may still hold those copies, no last good copy of this service's assets.
    inherited: Mutex<HashSet<AssetUUID>>,
    /// The files, by asset key, each opened container reads besides its own.
    ///
    /// A change to one is a change to the container. Kept across invalidations.
    pub(super) external_files: HashMap<AssetUUID, Vec<String>>,
    /// The assets, by uuid and type, whose last decode as that type failed.
    ///
    /// Forgotten when any asset changes or the index is replaced: only such a
    /// change can fix what made a load fail.
    pub(super) failed: HashSet<(AssetUUID, TypeId)>,
    /// Where [`request`](Self::request) files a decode for the `loading` family.
    pub(super) requests: Channel<DecodeRequest>,
    /// The assets, by uuid and type, with a decode filed and not taken in.
    pub(super) pending: HashSet<(AssetUUID, TypeId)>,
    /// How a decoded value of each type a typed request named goes into the
    /// store, for a type no [`AssetValueRegistration`] binds.
    pub(super) inserters: HashMap<TypeId, InsertFn>,
    /// Each asset's generation, which a decode in flight holds to.
    pub(super) generations: Arc<Generations>,
    /// The changed assets whose new value is being decoded, for `asset_reload`.
    reloading: HashSet<AssetUUID>,
    /// Whether what the references name must be read whole again: what was
    /// asked may not come. Read and cleared by the asset resolver.
    pub(super) reconcile: bool,
    /// The assets, by uuid and type, whose store copy is served while they are
    /// decoded again: the last good copy, replaced when the new value lands.
    pub(super) meanwhile: HashSet<(AssetUUID, TypeId)>,
    /// The project whose loose `assets/` it serves; `None` for a pack.
    ///
    /// A project index filed off the frame is taken in only for this project.
    project_root: Option<PathBuf>,
}

impl AssetService {
    /// Creates a service over the index `index_bytes`, reading through `io`.
    ///
    /// With a `manifest`, every read is checked against its BLAKE3 digest and
    /// refused on a mismatch.
    ///
    /// # Errors
    /// When `index_bytes` is no index.
    pub fn new(
        index_bytes: &[u8],
        io: Box<dyn AssetIo>,
        metrics_registry: Arc<MetricsRegistry>,
        manifest: Option<PackManifest>,
    ) -> Result<Self> {
        let index = AssetIndex::new(index_bytes)
            .context("Failed to initialize AssetIndex from index bytes")?;
        Ok(Self::over_index(index, io, metrics_registry, manifest))
    }

    /// Returns the service reading `index`'s assets through `io`.
    fn over_index(
        index: AssetIndex,
        io: Box<dyn AssetIo>,
        metrics_registry: Arc<MetricsRegistry>,
        manifest: Option<PackManifest>,
    ) -> Self {
        Self {
            reader: Arc::new(AssetReader {
                index: Arc::new(index),
                io: Arc::from(io),
                decoders: DecoderRegistry::new(metrics_registry),
                containers: HashMap::new(),
                manifest: manifest.map(Arc::new),
                refusals: None,
                trust: crate::trust::Trust::Project,
            }),
            store: AssetStore::new(),
            current: HashSet::new(),
            load_count: 0,
            opened: HashMap::new(),
            served_subs: HashMap::new(),
            served: HashSet::new(),
            changes: Channel::bounded(CHANGE_BACKLOG, WhenFull::DropOldest),
            changes_lost: AtomicBool::new(false),
            inherited: Mutex::new(HashSet::new()),
            external_files: HashMap::new(),
            failed: HashSet::new(),
            requests: Channel::bounded(REQUEST_BACKLOG, WhenFull::Reject),
            pending: HashSet::new(),
            inserters: HashMap::new(),
            generations: Arc::new(Generations::default()),
            reloading: HashSet::new(),
            reconcile: false,
            meanwhile: HashSet::new(),
            project_root: None,
        }
    }

    /// Returns a service of no asset, for a host until its project lands or without one.
    pub fn empty() -> Self {
        Self::over_index(
            AssetIndex::empty(),
            Box::new(FileLoader::new(Path::new(""))),
            Arc::new(MetricsRegistry::new()),
            None,
        )
    }

    /// Returns the project whose loose `assets/` this service serves; `None` for a pack.
    pub fn project_root(&self) -> Option<&Path> {
        self.project_root.as_deref()
    }

    /// Records that this service serves the loose `assets/` folder of the
    /// project at `project_root`.
    pub(crate) fn serve_project(&mut self, project_root: &Path) {
        self.project_root = Some(project_root.to_path_buf());
    }

    /// Returns the asset index, to enumerate or look up metadata by UUID.
    pub fn index(&self) -> &AssetIndex {
        &self.reader.index
    }

    /// Returns the reader decoding this service's assets, on any thread, without its lock.
    ///
    /// It fills none of the caches. A reader taken before a
    /// [`reindex`](Self::reindex) keeps the index it was taken with.
    pub fn reader(&self) -> Arc<AssetReader> {
        Arc::clone(&self.reader)
    }

    /// Returns the reader to change: its own, or a copy when one handed out still holds it.
    fn reader_mut(&mut self) -> &mut AssetReader {
        Arc::make_mut(&mut self.reader)
    }

    /// Sets the refusals this service reports the files it refuses to decode to.
    ///
    /// The refusals it reported to before hand their content, and what is reported
    /// to them later, over to `refusals`: a glTF resolver made before reports here.
    pub fn set_refusals(&mut self, refusals: Arc<crate::trust::Refusals>) {
        if let Some(former) = self.reader_mut().refusals.replace(Arc::clone(&refusals)) {
            if !Arc::ptr_eq(&former, &refusals) {
                former.hand_over_to(refusals);
            }
        }
    }

    /// Returns the refusals this service reports to; in memory only when none were set.
    pub fn refusals(&mut self) -> Arc<crate::trust::Refusals> {
        let refusals = &mut self.reader_mut().refusals;
        Arc::clone(refusals.get_or_insert_with(crate::trust::Refusals::detached))
    }

    /// Sets the trust the files are decoded at, which gives each decode its limits.
    ///
    /// `Project` until set. Set it before [`Self::register_default_decoders`]:
    /// the readers those decoders hold take it then.
    pub fn set_trust(&mut self, trust: crate::trust::Trust) {
        self.reader_mut().trust = trust;
    }

    /// Registers a decoder for a specific asset type.
    pub fn register_decoder<A: Stored>(
        &mut self,
        type_name: &str,
        decoder: impl super::decoder::AssetDecoder<A> + Send + Sync + 'static,
    ) {
        self.reader_mut().decoders.register::<A>(type_name, decoder);
    }

    /// Loads and decodes the asset `uuid` on the calling thread; returns its stored handle.
    ///
    /// The value lands in the store as a decode off the frame does.
    ///
    /// # Errors
    /// When the asset is not indexed, cannot be read, or does not decode as `A`.
    pub fn load<A: Stored>(&mut self, uuid: &AssetUUID) -> Result<AssetHandle<A>> {
        let key = (*uuid, TypeId::of::<A>());
        if let Some(handle) = self.current_copy::<A>(uuid) {
            return Ok(handle);
        }
        let (asset, container) = match self.decode_uncached::<A>(uuid) {
            Ok(decoded) => decoded,
            Err(e) => {
                self.failed.insert(key);
                return Err(e);
            }
        };
        if let Some(container) = container {
            self.served_subs.entry(container).or_default().insert(*uuid);
        }
        let handle = AssetHandle::new(asset);
        self.store
            .store::<A>()
            .write_recovered()
            .insert(*uuid, handle.clone());
        self.landed(key);
        Ok(handle)
    }

    /// Returns the copy of `uuid` as an `A` this service decoded into the store, if it holds one.
    ///
    /// A copy the store lost is not this service's: it is decoded again.
    pub(super) fn current_copy<A: Stored>(&mut self, uuid: &AssetUUID) -> Option<AssetHandle<A>> {
        let key = (*uuid, TypeId::of::<A>());
        if !self.current.contains(&key) {
            return None;
        }
        let copy = self.store.store::<A>().read_recovered().get(uuid).cloned();
        if copy.is_none() {
            self.current.remove(&key);
        }
        copy
    }

    /// Records that the copy of `key` in the store is the one this service decoded.
    pub(super) fn landed(&mut self, key: (AssetUUID, TypeId)) {
        let (uuid, _) = key;
        self.current.insert(key);
        self.failed.remove(&key);
        self.served.insert(uuid);
        self.inherited_mut().remove(&uuid);
        // The new value serves in place of the last good copy.
        self.meanwhile.remove(&key);
        self.load_count += 1;
    }

    /// Returns the asset `uuid` if cached, else files its decode off the frame.
    ///
    /// One [`DecodeRequest`] is filed while it is
    /// pending. [`Requested`](super::Requested) says `Failed` once its last decode
    /// failed and nothing changed since.
    pub fn request<A: Stored>(&mut self, uuid: &AssetUUID) -> super::requested::Requested<A> {
        self.request_off_frame(uuid)
    }

    /// Returns whether the asset `asset` names is in the store, else files its decode off the frame.
    ///
    /// A kind whose values have no type answers [`Failed`](super::RequestState::Failed).
    /// An asset no file of the index holds is served by the store's copy (a
    /// value made in code, named by a value that names it by uuid alone).
    pub fn request_named(&mut self, asset: NamedAsset) -> super::RequestState {
        let NamedAsset { uuid, kind, .. } = asset;
        let Some(binding) = AssetValueRegistration::of_kind(kind) else {
            log::warn!("asset {uuid}: the kind `{kind}` has no value to decode");
            return super::RequestState::Failed;
        };
        let key = (uuid, (binding.value)());
        if self.current.contains(&key) {
            if (binding.holds)(&self.store, uuid) {
                return super::RequestState::Ready;
            }
            self.current.remove(&key);
        }
        if self.failed.contains(&key) {
            return super::RequestState::Failed;
        }
        if self.reader.index.get_metadata(&uuid).is_none() && (binding.holds)(&self.store, uuid) {
            return super::RequestState::Ready;
        }
        self.file_decode(key);
        super::RequestState::Pending
    }

    /// Returns the store this service decodes into.
    pub fn store(&self) -> &AssetStore {
        &self.store
    }

    /// Decodes into `store` from now on.
    ///
    /// Nothing the store already holds is ready for this service until it decodes it,
    /// unless `store` is the one it decodes into already.
    pub fn use_store(&mut self, store: AssetStore) {
        if self.store.is_same(&store) {
            return;
        }
        self.store = store;
        self.current.clear();
        self.meanwhile.clear();
    }

    /// Returns the channel this service files its decode requests on.
    pub fn decode_requests(&self) -> Channel<khora_core::asset::DecodeRequest> {
        self.requests.clone()
    }

    /// Returns the `loading` family's decoding over the service `shared` holds.
    ///
    /// An [`AssetDecoding`](khora_core::asset::AssetDecoding) that decodes without
    /// holding the service's lock and leases each result on the files it read.
    pub fn decoding(shared: &Arc<Mutex<Self>>) -> Arc<dyn khora_core::asset::AssetDecoding> {
        Arc::new(super::off_frame::ServiceDecoding::new(shared))
    }

    /// Decodes the asset `uuid`, a sub-asset from its container, which it returns too.
    fn decode_uncached<A: Stored>(&mut self, uuid: &AssetUUID) -> Result<(A, Option<AssetUUID>)> {
        let reader = Arc::clone(&self.reader);
        let (metadata, source) = reader.source_of(uuid)?;

        if let AssetSource::Sub { container, label } = source {
            return self
                .extract_sub::<A>(*container, label, metadata.kind.name())
                .map(|asset| (asset, Some(*container)));
        }

        let bytes = reader.read(uuid, source)?;
        let (asset, files) = reader.decode_file(metadata, &bytes, TypeId::of::<A>())?;
        // A container decoded whole (a glTF as one mesh) reads the files beside
        // it as its parts do: a change to one is a change to it.
        if let Some(files) = files {
            self.external_files.insert(*uuid, files);
        }
        let asset = asset.downcast::<A>().map_err(|_| {
            anyhow!(
                "Decoder for type '{}' returned a different asset type than requested.",
                metadata.kind
            )
        })?;
        Ok((*asset, None))
    }

    /// Returns an asset's raw bytes, undecoded, for a scene load to decode itself.
    ///
    /// # Errors
    /// As [`AssetReader::read_raw`](super::AssetReader::read_raw).
    pub fn load_raw(&mut self, uuid: &AssetUUID) -> Result<Vec<u8>> {
        self.reader.read_raw(uuid)
    }

    /// Returns the inherited set, poisoning ignored: it holds plain uuids.
    pub(super) fn inherited_mut(&self) -> std::sync::MutexGuard<'_, HashSet<AssetUUID>> {
        self.inherited.lock_recovered()
    }

    /// Replaces the index with the one `index_bytes` encode, keeping cached handles.
    ///
    /// An asset whose bytes changed is to be invalidated too.
    ///
    /// # Errors
    /// When `index_bytes` is no index; the service is left as it was.
    pub fn reindex(&mut self, index_bytes: &[u8]) -> Result<()> {
        let new_index =
            AssetIndex::new(index_bytes).context("Failed to decode replacement VFS index bytes")?;
        self.reader_mut().index = Arc::new(new_index);
        self.failed.clear();
        self.reconcile = true;
        // Every decode in flight read the old index.
        self.generations.bump_all();
        self.pending.clear();
        Ok(())
    }

    /// Returns whether the last decode of `uuid`, as any type, failed and nothing changed since.
    ///
    /// Loading it again would fail the same way, so a caller resolving every tick skips it.
    pub fn has_failed(&self, uuid: &AssetUUID) -> bool {
        self.failed.iter().any(|(failed, _)| failed == uuid)
    }

    /// Returns the total number of assets loaded so far.
    pub fn load_count(&self) -> usize {
        self.load_count
    }

    /// Returns how many copies in the store this service decoded and whose files did not change since.
    pub fn cached_count(&self) -> usize {
        self.current.len()
    }
}

#[cfg(test)]
mod tests;
