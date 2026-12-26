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

//! `#[derive(Component)]`: the `Component` impl, the serializable mirror and
//! the component's serde impls through it, and the registrations a component
//! needs to be stored, saved, inspected and scanned for asset references.

mod attrs;
mod fields;
mod inventory;
mod keys;
mod merge_keys;
mod mirror;
mod references;
mod saved_view;
mod schema;
mod site;
mod soa;

use proc_macro::TokenStream;
use quote::{format_ident, quote, ToTokens};
use syn::ext::IdentExt;
use syn::{parse_macro_input, Data, DeriveInput};

use crate::script_fields::script_methods;
use attrs::ComponentAttrs;
use fields::FieldSplit;

pub(crate) fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let serializable_name = format_ident!("Serializable{}", name);
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    // Generate Component impl
    let component_impl = quote! {
        impl #impl_generics crate::ecs::component::Component for #name #ty_generics #where_clause {}
    };

    // Parse struct fields
    let fields = match &input.data {
        Data::Struct(data) => &data.fields,
        _ => {
            return TokenStream::from(quote! {
                #component_impl
                compile_error!("Component derive only supports structs");
            });
        }
    };

    // A wrong key on the type and one on a field are both reported.
    let attrs = ComponentAttrs::of(&input);
    let no_serializable = attrs.as_ref().is_ok_and(|attrs| attrs.no_serializable);
    let (attrs, split) = match (attrs, FieldSplit::of(fields, no_serializable)) {
        (Ok(attrs), Ok(split)) => (attrs, split),
        (Err(mut error), Err(fields)) => {
            error.combine(fields);
            return TokenStream::from(error.to_compile_error());
        }
        (Err(error), _) | (_, Err(error)) => return TokenStream::from(error.to_compile_error()),
    };
    let script_methods = script_methods(fields, &split.included);

    let (component_impl, soa_layout_impl) =
        match soa::component_impls(&input, fields, &script_methods, attrs.layout_soa) {
            Ok(impls) => impls,
            Err(error) => return TokenStream::from(error.into_token_stream()),
        };

    let domain_registration = inventory::domain_registration(name, attrs.domain.as_ref());

    // Never saved, so it names no asset and is no holder of references.
    if attrs.no_serializable {
        return TokenStream::from(quote! {
            #component_impl
            #domain_registration
            #soa_layout_impl
        });
    }

    let field_schema = schema::field_schema(fields, &split.included);
    let mirror = mirror::mirror(&input, &serializable_name, fields, &split);

    let traced_of = format_ident!("__khora_traced_of_{}", name);
    let saved_fields: Vec<String> = split
        .included
        .iter()
        .filter_map(|field| field.ident.as_ref())
        .map(|ident| ident.unraw().to_string())
        .collect();
    let registration = inventory::component_registration(
        name,
        &serializable_name,
        &attrs,
        &split.merge,
        &field_schema,
        &traced_of,
    );
    let serde_impls = saved_view::serde_impls(&input, fields, &split.included, &serializable_name);
    let references = references::registration(name, &traced_of);
    let expanded = quote! {
        #component_impl
        #domain_registration

        // The mirror's schema, traced once: it cannot change while the
        // program runs. Its fields are named by their current names: a
        // field also read under an older one is not told apart by the trace.
        #[doc(hidden)]
        #[allow(non_snake_case)]
        fn #traced_of() -> &'static crate::scene::schema::Traced {
            static CELL: ::std::sync::OnceLock<crate::scene::schema::Traced> =
                ::std::sync::OnceLock::new();
            crate::scene::schema::traced_once::<#serializable_name>(
                &CELL,
                stringify!(#name),
                &[#(#saved_fields),*],
            )
        }
        #soa_layout_impl
        #mirror
        #serde_impls
        #registration
        #references
    };

    TokenStream::from(expanded)
}
