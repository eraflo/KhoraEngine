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

//! `data.pack` being written: its header, then its entries one after the other.

use anyhow::{Context, Result};
use khora_core::asset::{AssetUUID, CompressionKind};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::Path,
};

use crate::asset::{PackLoader, PackManifest, PackedFile, PACK_FLAG_LZ4, PACK_FLAG_MANIFEST};

/// The pack file of a build, and what its entries are so far.
pub(super) struct PackFile {
    /// The file, its header written.
    file: File,
    /// How many assets the header says it holds.
    asset_count: u32,
    /// The compression the build asks for.
    compression: CompressionKind,
    /// Where the next entry starts, from the end of the header.
    offset: u64,
    /// Whether an entry was written LZ4-compressed.
    any_lz4: bool,
    /// The digests to sign, for a signed pack.
    manifest: Option<PackManifest>,
    /// How many files the build has started on.
    pub(super) streamed: usize,
    /// How many files the build reads in all.
    pub(super) to_stream: usize,
}

impl PackFile {
    /// Creates the file at `path` for `asset_count` assets, out of `to_stream` files to read.
    pub(super) fn create(
        path: &Path,
        asset_count: u32,
        to_stream: usize,
        compression: CompressionKind,
        manifest: Option<PackManifest>,
    ) -> Result<Self> {
        let file =
            File::create(path).with_context(|| format!("Failed to create {}", path.display()))?;
        let mut created = Self {
            file,
            asset_count,
            compression,
            offset: 0,
            any_lz4: false,
            manifest,
            streamed: 0,
            to_stream,
        };
        created
            .write_header()
            .context("Failed to write pack header")?;
        Ok(created)
    }

    /// Appends `raw`, the bytes of the asset `uuid` at `path`; returns where they are.
    pub(super) fn write_asset(
        &mut self,
        uuid: AssetUUID,
        path: &str,
        raw: Vec<u8>,
    ) -> Result<PackedFile> {
        // Uncompressed: the runtime checks the bytes after decompressing them.
        if let Some(manifest) = self.manifest.as_mut() {
            manifest.insert(uuid, &raw);
        }
        self.write(path, raw)
    }

    /// Appends `raw`, the bytes of the external file at `path`; returns where they are.
    pub(super) fn write_external(&mut self, path: &str, raw: Vec<u8>) -> Result<PackedFile> {
        if let Some(manifest) = self.manifest.as_mut() {
            manifest.insert_external_file(path, &raw);
        }
        self.write(path, raw)
    }

    /// Writes the header again, as the entries turned out; returns their bytes, and the manifest.
    pub(super) fn finish(mut self) -> Result<(u64, Option<PackManifest>)> {
        self.file
            .seek(SeekFrom::Start(0))
            .context("Failed to rewind data.pack")?;
        self.write_header()?;
        self.file.flush().context("Failed to flush data.pack")?;
        Ok((self.offset, self.manifest))
    }

    /// Writes the header where the file stands: the entries' offsets count from its end.
    fn write_header(&mut self) -> Result<()> {
        let mut flags = 0;
        if self.manifest.is_some() {
            flags |= PACK_FLAG_MANIFEST;
        }
        if self.any_lz4 {
            flags |= PACK_FLAG_LZ4;
        }
        PackLoader::write_header(&mut self.file, self.asset_count, flags)
    }

    /// Appends `raw`, compressed when that makes it smaller; returns where it is.
    fn write(&mut self, path: &str, raw: Vec<u8>) -> Result<PackedFile> {
        let uncompressed_size = raw.len() as u64;
        let (bytes, compression) = match self.compression {
            CompressionKind::None => (raw, CompressionKind::None),
            CompressionKind::Lz4 => {
                let compressed = lz4_flex::block::compress(&raw);
                // Skip compression when it makes the entry larger
                // (already-compressed media: PNG, OGG, FBX).
                if compressed.len() < raw.len() {
                    (compressed, CompressionKind::Lz4)
                } else {
                    (raw, CompressionKind::None)
                }
            }
        };
        self.any_lz4 |= compression == CompressionKind::Lz4;
        self.file
            .write_all(&bytes)
            .with_context(|| format!("Failed to append {path} to data.pack"))?;
        let written = PackedFile {
            path: path.to_owned(),
            offset: self.offset,
            size: bytes.len() as u64,
            uncompressed_size,
            compression,
        };
        self.offset += written.size;
        Ok(written)
    }
}
