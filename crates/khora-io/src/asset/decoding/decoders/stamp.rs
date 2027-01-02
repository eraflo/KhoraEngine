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

//! Decodes a `.kstamp` into the scene record it holds.
//!
//! A stamp is an asset like any other: decoded once and kept by the
//! [`AssetService`](crate::asset::AssetService), so a bullet spawned every
//! frame reads nothing from the disk, and dropped by its `invalidate` when the
//! file changes.

use khora_core::scene::SceneFile;
use khora_data::scene::{read_scene_file, StampAsset};

use crate::asset::{AssetDecoder, DecoderRegistration};

/// Decodes a stamp file into its record.
#[derive(Clone, Default)]
pub struct StampDecoder;

impl AssetDecoder<StampAsset> for StampDecoder {
    fn sniff(&self, head: &[u8]) -> bool {
        head.starts_with(&khora_core::scene::HEADER_MAGIC_BYTES)
    }

    fn limits(&self, trust: crate::trust::Trust) -> crate::trust::Limits {
        crate::trust::Limits::of(crate::trust::FileKind::Text, trust)
    }

    fn load(
        &self,
        bytes: &[u8],
    ) -> Result<StampAsset, Box<dyn std::error::Error + Send + Sync + 'static>> {
        let file = SceneFile::from_bytes(bytes).map_err(|error| format!("{error:?}"))?;
        let record = read_scene_file(&file).map_err(|error| error.to_string())?;
        Ok(StampAsset(record))
    }
}

inventory::submit! {
    DecoderRegistration {
        kind: khora_core::asset::kinds::STAMP,
        register: |svc| {
            svc.register_decoder::<StampAsset>(khora_core::asset::kinds::STAMP.name(), StampDecoder);
        },
        dependencies_of: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_are_no_scene_file_are_refused() {
        assert!(StampDecoder.load(b"not a scene").is_err());
    }
}
