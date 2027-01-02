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

//! The pack builder: a project's `assets/` bundled into `data.pack` and `index.bin`,
//! and a signed `manifest.bin` when it is given a signer.
//!
//! See the book: reference/formats.md, "`.pack` — asset archive".

use anyhow::{anyhow, Context, Result};
use crossbeam_channel::Sender;
use khora_core::asset::{asset_key, AssetMetadata, AssetSource, CompressionKind};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::asset::reader::packed_key;
use crate::asset::{AssetIdRegistry, AssetIndex, IndexBuilder, LeftOutFile, PackManifest};
use crate::levels::parse_directives;
use crate::trust::{FileGuard, ProjectFile, Refusals, Trust};

mod external_files;
mod pack_file;
mod pack_output;
mod pack_progress;

use external_files::{external_paths, read_external, ExternalFiles};
use pack_file::PackFile;
pub use pack_output::PackOutput;
pub use pack_progress::PackProgress;

/// The name of the pack's file of asset bytes.
const DATA_PACK: &str = "data.pack";

/// Builds a release pack from a project's `assets/` directory.
///
/// ```ignore
/// use khora_io::asset::{PackBuilder, PackProgress};
///
/// let (tx, rx) = crossbeam_channel::unbounded::<PackProgress>();
/// std::thread::spawn(move || {
///     while let Ok(ev) = rx.recv() { /* update UI */ }
/// });
///
/// let out = PackBuilder::new(&project_assets_dir, &dest_dir)
///     .with_progress(tx)
///     .build()?;
/// ```
pub struct PackBuilder<'a> {
    assets_root: &'a Path,
    dest_dir: &'a Path,
    progress: Option<Sender<PackProgress>>,
    compression: CompressionKind,
    /// What signs `manifest.bin`; none, no manifest is written.
    signer: Option<&'a super::signing::PackSigner>,
    /// Where the build's refusals are reported.
    refusals: Arc<Refusals>,
}

impl<'a> PackBuilder<'a> {
    /// Returns a builder packing `assets_root`, a project's `assets/`, into `dest_dir`.
    ///
    /// `dest_dir` is created if missing.
    pub fn new(assets_root: &'a Path, dest_dir: &'a Path) -> Self {
        Self {
            assets_root,
            dest_dir,
            progress: None,
            compression: CompressionKind::None,
            signer: None,
            refusals: Refusals::detached(),
        }
    }

    /// Forwards the build's progress to `tx`; the sends never block nor fail the build.
    pub fn with_progress(mut self, tx: Sender<PackProgress>) -> Self {
        self.progress = Some(tx);
        self
    }

    /// Sets the per-entry compression; [`CompressionKind::None`] by default.
    ///
    /// With LZ4, each asset is compressed alone, so the runtime decompresses it on demand.
    pub fn with_compression(mut self, compression: CompressionKind) -> Self {
        self.compression = compression;
        self
    }

    /// Signs the pack with `signer`, writing `manifest.bin` over the `index.bin` built.
    ///
    /// A build without a signer writes no manifest, and a runtime refuses its pack.
    pub fn with_signer(mut self, signer: &'a super::signing::PackSigner) -> Self {
        self.signer = Some(signer);
        self
    }

    /// Reports the build's refusals to `refusals`, the run's; kept in memory by default.
    ///
    /// Each refusal is logged as well.
    pub fn with_refusals(mut self, refusals: Arc<Refusals>) -> Self {
        self.refusals = refusals;
        self
    }

    /// Builds the pack, writing `data.pack`, `index.bin` and, when signed, `manifest.bin`.
    ///
    /// Two builds of one tree write byte-identical files. Every file is read
    /// through a [`FileGuard`] at the trust of a trusted project, reporting to
    /// the build's refusals ([`Self::with_refusals`]): the assets and their
    /// external files under the assets root, the identity registry under the
    /// project root, the assets root's parent. An external file the guard
    /// refuses — its path leaving the assets root, by `..` or through a link,
    /// or its size over its container's cap — or that is missing is left out of
    /// the pack, listed in [`PackOutput::left_out`] and logged, and the build
    /// goes on. Its progress ends in [`PackProgress::Finished`], or in
    /// [`PackProgress::Failed`] naming the cause. See the book:
    /// concepts/trust.md, "The guard".
    ///
    /// # Errors
    ///
    /// When the identity registry is refused or cannot be read; when `saves.ron` is, or what it
    /// says is wrong; when an asset
    /// is refused or cannot be read; when an external file exists but cannot be
    /// read; when an index entry has no path of its own; when `data.pack`,
    /// `index.bin` or `manifest.bin` cannot be written, or the manifest signed.
    pub fn build(self) -> Result<PackOutput> {
        let built = self.build_files();
        if let Err(error) = &built {
            self.send_progress(PackProgress::Failed {
                message: format!("{error:#}"),
            });
        }
        built
    }

    /// Builds the pack as [`Self::build`] says, but sends no `Failed`.
    fn build_files(&self) -> Result<PackOutput> {
        std::fs::create_dir_all(self.dest_dir).with_context(|| {
            format!(
                "Failed to create pack destination: {}",
                self.dest_dir.display()
            )
        })?;
        // Build Game runs for a trusted project only.
        let guard_of =
            |root: &Path| FileGuard::new(root, Trust::Project, Arc::clone(&self.refusals));
        let project_root = self.assets_root.parent().unwrap_or(self.assets_root);
        let registry = registry_of(&guard_of(project_root), project_root)?;
        let directives = directives_of(&guard_of(project_root))?;
        let guard = guard_of(self.assets_root);
        let mut metadata = IndexBuilder::new(guard_of(self.assets_root))
            .with_registry(&registry)
            .build_metadata()
            .context("Pack: failed to build asset metadata")?;
        let ExternalFiles {
            to_pack,
            mut left_out,
        } = external_paths(&guard, &metadata)?;
        let asset_count = metadata.len();

        let mut file =
            self.start_file(&metadata, to_pack.len() + usize::from(directives.is_some()))?;
        self.write_assets(&mut file, &guard, &mut metadata)?;
        let mut external_files = Vec::with_capacity(to_pack.len());
        for (path, kind) in to_pack {
            self.start(&mut file, &path);
            match read_external(&guard, &path, kind)? {
                Ok(raw) => external_files.push(file.write_external(&path, raw)?),
                Err(reason) => left_out.push(LeftOutFile { path, reason }),
            }
        }
        if let Some(raw) = directives {
            let path = packed_key(ProjectFile::SaveDirectives);
            self.start(&mut file, &path);
            external_files.push(file.write_external(&path, raw)?);
        }
        let (pack_bytes, manifest) = file.finish()?;

        let index_bin = self.dest_dir.join("index.bin");
        let encoded = AssetIndex::encode(&metadata, &external_files)
            .map_err(|e| anyhow!("Failed to encode index: {}", e))?;
        write_file(&index_bin, &encoded)?;
        let manifest_bin = self.write_manifest(manifest, &encoded)?;
        self.send_progress(PackProgress::Finished {
            asset_count,
            pack_bytes,
        });

        left_out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(PackOutput {
            index_bin,
            data_pack: self.dest_dir.join(DATA_PACK),
            manifest_bin,
            asset_count,
            left_out,
            pack_bytes,
        })
    }

    /// Creates `data.pack`, its header written, for the assets of `metadata` and `others` files more.
    fn start_file(&self, metadata: &[AssetMetadata], others: usize) -> Result<PackFile> {
        // Progress counts the files read: the assets and the external files,
        // a refused one included. A sub-asset has no bytes, so is not one of
        // them, though it stays in the index and in the header's count.
        let is_file =
            |meta: &&AssetMetadata| !matches!(meta.default_source(), Some(AssetSource::Sub { .. }));
        PackFile::create(
            &self.dest_dir.join(DATA_PACK),
            metadata.len() as u32,
            metadata.iter().filter(is_file).count() + others,
            self.compression,
            self.signer.map(|_| PackManifest::new()),
        )
    }

    /// Writes the bytes of every asset of `metadata` into `file`, each entry told where they are.
    fn write_assets(
        &self,
        file: &mut PackFile,
        guard: &FileGuard,
        metadata: &mut [AssetMetadata],
    ) -> Result<()> {
        for meta in metadata {
            let rel_path = match meta.default_source() {
                Some(AssetSource::Path(p)) => p.clone(),
                // A sub-asset has no bytes of its own: it is extracted from
                // its container, which is packed under its own uuid. Its
                // entry goes to the packed index as it is.
                Some(AssetSource::Sub { .. }) => continue,
                Some(AssetSource::Packed { .. }) => {
                    return Err(anyhow!(
                        "Pack: asset {:?} already has a Packed variant; \
                         IndexBuilder must produce Path variants",
                        meta.uuid
                    ));
                }
                None => {
                    return Err(anyhow!(
                        "Pack: asset {:?} has no 'default' variant",
                        meta.uuid
                    ));
                }
            };
            let rel_str = asset_key(&rel_path);
            self.start(file, &rel_str);
            let raw = guard
                .read(&rel_path)
                .with_context(|| format!("Pack: failed to read the asset '{rel_str}'"))?;
            let written = file.write_asset(meta.uuid, &rel_str, raw)?;
            meta.variants
                .insert(AssetMetadata::DEFAULT_VARIANT.to_owned(), written.source());
        }
        Ok(())
    }

    /// Signs `manifest` over the `index` just written; returns where, `None` for an unsigned pack.
    ///
    /// A pack whose index or manifest changed does not verify.
    fn write_manifest(
        &self,
        manifest: Option<PackManifest>,
        index: &[u8],
    ) -> Result<Option<PathBuf>> {
        let (Some(manifest), Some(signer)) = (manifest, self.signer) else {
            return Ok(None);
        };
        let path = self.dest_dir.join("manifest.bin");
        let bytes = signer
            .sign(&manifest, index)
            .and_then(|signed| signed.encode())
            .context("Failed to sign the manifest")?;
        write_file(&path, &bytes)?;
        Ok(Some(path))
    }

    /// Says that the file at `path` is the next one read for `file`.
    fn start(&self, file: &mut PackFile, path: &str) {
        self.send_progress(PackProgress::Started {
            rel_path: path.to_owned(),
            current: file.streamed,
            total: file.to_stream,
        });
        file.streamed += 1;
    }

    fn send_progress(&self, ev: PackProgress) {
        if let Some(tx) = &self.progress {
            // Best-effort — disconnected receiver is fine.
            let _ = tx.send(ev);
        }
    }
}

/// Returns the identity registry of the project at `root`, which `guard` reads.
///
/// The editor's own, so a renamed asset keeps its frozen UUID in the pack, as in development:
/// packed without it, it would ship under another identity.
///
/// # Errors
///
/// It is refused, cannot be read, or does not parse.
fn registry_of(guard: &FileGuard, root: &Path) -> Result<AssetIdRegistry> {
    let path = root.join(ProjectFile::IdentityRegistry.rel_path());
    let unread = |why: String| {
        let path = path.display();
        anyhow!("Pack: the asset identity registry {path} is not read: {why}")
    };
    let registry = AssetIdRegistry::load(guard).map_err(|error| unread(error.to_string()))?;
    if !registry.is_read() {
        return Err(unread("it does not parse".to_owned()));
    }
    Ok(registry)
}

/// Writes `bytes` to the file at `path`.
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes).with_context(|| format!("Failed to write {}", path.display()))
}

/// Returns the `saves.ron` of the project `guard` reads, checked; `None` when it has none.
///
/// # Errors
///
/// It is refused, cannot be read, or says something wrong: a game never ships with one it cannot
/// apply.
fn directives_of(guard: &FileGuard) -> Result<Option<Vec<u8>>> {
    let bytes = match guard.read_project_file(ProjectFile::SaveDirectives) {
        Ok(bytes) => bytes,
        Err(error) if error.is_missing() => return Ok(None),
        Err(error) => return Err(anyhow!("Pack: saves.ron cannot be read: {error}")),
    };
    parse_directives(&bytes).map_err(|error| anyhow!("Pack: {error}"))?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests;
