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

//! The registration that makes a derived component a holder of asset
//! references when its saved form can name an asset.

use quote::{quote, ToTokens};

/// Returns the `AssetReferenceRegistration` of the component `name`.
///
/// It holds references when the schema of its mirror, traced once by
/// `traced_of`, names an asset; its references are listed through its
/// `Serialize` impl, the fields its mirror saves.
pub(super) fn registration(name: &syn::Ident, traced_of: &syn::Ident) -> impl ToTokens {
    quote! {
        inventory::submit! {
            crate::assets::AssetReferenceRegistration::component::<#name>(
                stringify!(#name),
                || #traced_of().names_assets,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The registration names the component and asks the component's traced
    /// schema whether it names assets.
    #[test]
    fn the_trace_of_the_mirror_decides_the_holder() {
        let expanded = registration(
            &quote::format_ident!("Loadout"),
            &quote::format_ident!("__khora_traced_of_Loadout"),
        )
        .into_token_stream()
        .to_string()
        .replace(' ', "");

        assert!(
            expanded.contains("AssetReferenceRegistration::component::<Loadout>"),
            "{expanded}"
        );
        assert!(
            expanded.contains("__khora_traced_of_Loadout().names_assets"),
            "{expanded}"
        );
    }
}
