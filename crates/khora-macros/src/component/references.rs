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
/// It holds references when the schema of its mirror `serializable_name`,
/// traced once into `schema_cell`, names an asset; its references are listed
/// through its `Serialize` impl, the fields its mirror saves.
pub(super) fn registration(
    name: &syn::Ident,
    serializable_name: &syn::Ident,
    schema_cell: &syn::Ident,
) -> impl ToTokens {
    quote! {
        inventory::submit! {
            crate::assets::AssetReferenceRegistration::component::<#name>(
                stringify!(#name),
                || {
                    crate::scene::schema::traced_once::<#serializable_name>(
                        &#schema_cell,
                        stringify!(#name),
                    )
                    .names_assets
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The registration names the component and asks its mirror's traced
    /// schema whether it names assets.
    #[test]
    fn the_trace_of_the_mirror_decides_the_holder() {
        let expanded = registration(
            &quote::format_ident!("Loadout"),
            &quote::format_ident!("SerializableLoadout"),
            &quote::format_ident!("CELL"),
        )
        .into_token_stream()
        .to_string()
        .replace(' ', "");

        assert!(
            expanded.contains("AssetReferenceRegistration::component::<Loadout>"),
            "{expanded}"
        );
        assert!(
            expanded.contains("traced_once::<SerializableLoadout>(&CELL"),
            "{expanded}"
        );
    }
}
