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

//! The `DecoderRegistration` inventory entry: an asset decoder registered on
//! the `AssetService` at startup.

use std::collections::HashSet;

use khora_core::asset::{kinds, AssetKind, AssetUUID};

use crate::asset::AssetService;

/// The kinds the asset service registers the decoders of itself, outside `inventory`.
///
/// [`AssetService::register_default_decoders`] and
/// [`AssetService::register_packed_decoders`] give them a decoder that needs the
/// service (a glTF's resolver), registered after the inventory's.
const DECODED_BY_THE_SERVICE: [AssetKind; 2] = [kinds::SOUND, kinds::MESH];

/// Returns the direct dependencies the file at `path` names in its `bytes`, possibly repeated.
///
/// `path` is the file's forward-slash key under `assets/`; `uuid_of` gives the
/// UUID of a path the bytes name, the one its target is indexed under.
pub type DependenciesOf =
    fn(path: &str, bytes: &[u8], uuid_of: &dyn Fn(&str) -> AssetUUID) -> Vec<AssetUUID>;

/// Inventory entry for an `AssetDecoder` registered on every [`AssetService`] at startup.
///
/// For a kind with one canonical decoder (`texture`, `font`): one registration
/// per kind, which the engine checks at boot ([`check_decoder_registrations`]). A kind whose
/// backends compete (`sound`, `mesh`) is registered at the call site instead;
/// `decoders/audio/mod.rs` and `decoders/mesh/mod.rs` say why.
///
/// ```ignore
/// inventory::submit! {
///     DecoderRegistration {
///         kind: kinds::TEXTURE,
///         register: |svc| {
///             svc.register_decoder::<CpuTexture>(kinds::TEXTURE.name(), TextureDecoder);
///         },
///         dependencies_of: None,
///     }
/// }
/// ```
pub struct DecoderRegistration {
    /// The asset kind the decoder handles, that of its files' extensions
    /// ([`kind_for_extension`](crate::asset::kind_for_extension)).
    pub kind: AssetKind,
    /// Registers the decoder on an [`AssetService`].
    ///
    /// A plain function pointer, so the entry is `'static` for `inventory::submit!`.
    pub register: fn(&mut AssetService),
    /// Reads the assets a file of the kind depends on, for the asset index.
    ///
    /// `None` for a kind whose files name no other asset; the index then never
    /// reads them.
    pub dependencies_of: Option<DependenciesOf>,
}

inventory::collect!(DecoderRegistration);

/// Checks that `registrations` give each kind one decoder.
///
/// A registration is the canonical decoder of its kind. Two would decode a file
/// with one (the last registered) and read its dependencies with the other (the
/// first with a reader); so would one for a kind the service decodes itself,
/// sound or mesh, whose decoder replaces it.
///
/// # Errors
///
/// The first kind registered twice, or registered while the service decodes
/// it itself, in a message naming it.
pub fn check_decoder_registrations<'a>(
    registrations: impl IntoIterator<Item = &'a DecoderRegistration>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for registration in registrations {
        if DECODED_BY_THE_SERVICE.contains(&registration.kind) {
            return Err(format!(
                "the asset kind `{}` has a decoder registration, but the asset service registers its decoder itself",
                registration.kind
            ));
        }
        if !seen.insert(registration.kind) {
            return Err(format!(
                "the asset kind `{}` has two decoder registrations",
                registration.kind
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, AssetKind, AssetUUID};

    use super::{check_decoder_registrations, DecoderRegistration};

    /// Reads no dependency.
    fn no_dependency(_: &str, _: &[u8], _: &dyn Fn(&str) -> AssetUUID) -> Vec<AssetUUID> {
        Vec::new()
    }

    /// A registration of `kind` that registers nothing.
    fn of(kind: AssetKind, dependencies_of: bool) -> DecoderRegistration {
        DecoderRegistration {
            kind,
            register: |_| {},
            dependencies_of: dependencies_of.then_some(no_dependency as _),
        }
    }

    /// **A kind the service decodes itself takes no registration**: its
    /// decoder would be replaced, its dependency reader still read.
    #[test]
    fn a_registration_of_a_kind_the_service_decodes_itself_is_refused() {
        for kind in [kinds::SOUND, kinds::MESH] {
            for reads in [true, false] {
                let refusal = check_decoder_registrations([&of(kind, reads)])
                    .expect_err("the service registers this kind's decoder itself");
                assert!(
                    refusal.contains(&format!("`{kind}`")),
                    "names the kind: {refusal}"
                );
            }
        }
    }

    /// **The built-in decoders give each kind one registration.**
    #[test]
    fn the_registered_decoders_are_one_per_kind() {
        assert_eq!(
            check_decoder_registrations(inventory::iter::<DecoderRegistration>),
            Ok(())
        );
    }

    /// **A kind registered twice is refused**, whether or not either reads
    /// dependencies; two kinds with one registration each are not.
    #[test]
    fn a_kind_with_two_decoder_registrations_is_refused() {
        let (material, script) = (of(kinds::MATERIAL, true), of(kinds::SCRIPT, true));
        assert_eq!(check_decoder_registrations([&material, &script]), Ok(()));

        for (first, second) in [(true, true), (true, false), (false, false)] {
            let refusal = check_decoder_registrations([
                &of(kinds::MATERIAL, first),
                &script,
                &of(kinds::MATERIAL, second),
            ])
            .expect_err("a kind registered twice");
            assert!(refusal.contains("`material`"), "names the kind: {refusal}");
        }
    }
}
