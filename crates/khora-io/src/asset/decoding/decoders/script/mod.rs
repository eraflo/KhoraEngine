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

//! Script decoder: `.erg` bytes → [`ScriptModule`], its source and imports.
//!
//! It does not compile: an `import` needs the whole reachable set, and a
//! decoder sees one file.

use anyhow::{Context, Result};
use khora_core::asset::ScriptModule;

use crate::asset::{AssetDecoder, DecoderRegistration};

mod dependencies;

use dependencies::script_dependencies;

/// Decodes a `.erg` file into its source and its import list.
///
/// A file that does not parse still decodes, so the editor can report the
/// syntax error against it; only bytes that are not UTF-8 are refused.
#[derive(Clone, Default)]
pub struct ScriptDecoder;

impl AssetDecoder<ScriptModule> for ScriptDecoder {
    fn sniff(&self, head: &[u8]) -> bool {
        crate::trust::looks_like_text(head)
    }

    fn limits(&self, trust: crate::trust::Trust) -> crate::trust::Limits {
        crate::trust::Limits::of(crate::trust::FileKind::Text, trust)
    }

    fn load(
        &self,
        bytes: &[u8],
    ) -> Result<ScriptModule, Box<dyn std::error::Error + Send + Sync + 'static>> {
        let source =
            String::from_utf8(bytes.to_vec()).context("Ergon source is not valid UTF-8")?;
        let imports = khora_script::modules::imports_of(&source);
        Ok(ScriptModule::new(source, imports))
    }
}

inventory::submit! {
    DecoderRegistration {
        kind: khora_core::asset::kinds::SCRIPT,
        register: |svc| {
            svc.register_decoder::<ScriptModule>(khora_core::asset::kinds::SCRIPT.name(), ScriptDecoder);
        },
        dependencies_of: Some(script_dependencies),
    }
}

#[cfg(test)]
mod tests;
