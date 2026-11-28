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

//! A derived component's own serde impls: its saved fields, written through
//! a borrowed view of them, and read back through its mirror.

use quote::{quote, ToTokens};
use syn::{DeriveInput, Fields};

/// Returns `Serialize` and `Deserialize` for the component `input`, in the
/// form of its mirror `serializable_name`.
///
/// `Serialize` writes a `SavedView` borrowing the `saved` fields, the ones the
/// mirror holds, under the component's name: no copy of the component. So a
/// component held as a field of another is written as its mirror would be,
/// and listing its asset references (`AssetReferences`, implemented for every
/// `Serialize` type) walks what a save writes. `Deserialize` reads the mirror
/// and converts it.
pub(super) fn serde_impls(
    input: &DeriveInput,
    fields: &Fields,
    saved: &[&syn::Field],
    serializable_name: &syn::Ident,
) -> impl ToTokens {
    let name = &input.ident;
    let view = saved_view(name, fields, saved);
    quote! {
        const _: () = {
            #view

            impl serde::Serialize for #name {
                fn serialize<S: serde::Serializer>(
                    &self,
                    serializer: S,
                ) -> ::std::result::Result<S::Ok, S::Error> {
                    serde::Serialize::serialize(&SavedView::of(self), serializer)
                }
            }

            impl<'de> serde::Deserialize<'de> for #name {
                fn deserialize<D: serde::Deserializer<'de>>(
                    deserializer: D,
                ) -> ::std::result::Result<Self, D::Error> {
                    <#serializable_name as serde::Deserialize>::deserialize(deserializer)
                        .map(Self::from)
                }
            }
        };
    }
}

/// Returns `SavedView` and its `of`: the `saved` fields of the component `name`, borrowed.
///
/// They are in the order and shape its mirror writes them, serialized under
/// `name`: a braced struct, a tuple struct, or a unit struct when the mirror is one.
fn saved_view(name: &syn::Ident, fields: &Fields, saved: &[&syn::Field]) -> impl ToTokens {
    let serde_name = name.to_string();
    let types: Vec<_> = saved.iter().map(|field| &field.ty).collect();
    match fields {
        Fields::Named(_) if !saved.is_empty() => {
            let names: Vec<_> = saved.iter().map(|field| &field.ident).collect();
            quote! {
                #[derive(serde::Serialize)]
                #[serde(rename = #serde_name)]
                struct SavedView<'a> {
                    #(#names: &'a #types),*
                }

                impl<'a> SavedView<'a> {
                    fn of(component: &'a #name) -> Self {
                        Self { #(#names: &component.#names),* }
                    }
                }
            }
        }
        Fields::Unnamed(_) if !saved.is_empty() => {
            let positions: Vec<syn::Index> = fields
                .iter()
                .enumerate()
                .filter(|(_, field)| saved.iter().any(|kept| std::ptr::eq(*kept, *field)))
                .map(|(position, _)| syn::Index::from(position))
                .collect();
            quote! {
                #[derive(serde::Serialize)]
                #[serde(rename = #serde_name)]
                struct SavedView<'a>(#(&'a #types),*);

                impl<'a> SavedView<'a> {
                    fn of(component: &'a #name) -> Self {
                        Self(#(&component.#positions),*)
                    }
                }
            }
        }
        // A tuple component whose every field is skipped: its mirror is a
        // tuple struct of no field, and it is written as one.
        Fields::Unnamed(_) => quote! {
            #[derive(serde::Serialize)]
            #[serde(rename = #serde_name)]
            struct SavedView();

            impl SavedView {
                fn of(_: &#name) -> Self {
                    Self()
                }
            }
        },
        // A marker, or a braced component whose every field is skipped: its
        // mirror is a unit struct.
        _ => quote! {
            #[derive(serde::Serialize)]
            #[serde(rename = #serde_name)]
            struct SavedView;

            impl SavedView {
                fn of(_: &#name) -> Self {
                    Self
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns `tokens` as text, without spaces.
    fn text(tokens: impl ToTokens) -> String {
        tokens.into_token_stream().to_string().replace(' ', "")
    }

    /// The view borrows only the fields the mirror saves, under the
    /// component's name, and the component reads back through its mirror.
    #[test]
    fn only_the_saved_fields_are_written_and_the_mirror_is_read() {
        let input: DeriveInput = syn::parse_quote! { struct Loadout { mesh: Worn, cached: Spare } };
        let syn::Data::Struct(data) = &input.data else {
            unreachable!("a struct was parsed")
        };
        let saved: Vec<&syn::Field> = data.fields.iter().take(1).collect();
        let mirror = quote::format_ident!("SerializableLoadout");
        let expanded = text(serde_impls(&input, &data.fields, &saved, &mirror));

        assert!(expanded.contains("mesh:&'aWorn"), "{expanded}");
        assert!(!expanded.contains("cached"), "{expanded}");
        assert!(
            expanded.contains("#[serde(rename=\"Loadout\")]"),
            "{expanded}"
        );
        assert!(
            expanded.contains("<SerializableLoadoutasserde::Deserialize>::deserialize"),
            "{expanded}"
        );
    }

    /// A tuple component borrows its saved fields by position, skipping the
    /// others; one that saves none writes a tuple of none, as its mirror does.
    #[test]
    fn a_tuple_component_borrows_its_saved_fields_by_position() {
        let input: DeriveInput = syn::parse_quote! { struct Pair(Skipped, Worn); };
        let syn::Data::Struct(data) = &input.data else {
            unreachable!("a struct was parsed")
        };
        let kept: Vec<&syn::Field> = data.fields.iter().skip(1).collect();
        let expanded = text(saved_view(&input.ident, &data.fields, &kept));
        assert!(expanded.contains("Self(&component.1)"), "{expanded}");

        let none = text(saved_view(&input.ident, &data.fields, &[]));
        assert!(none.contains("structSavedView();"), "{none}");
    }
}
