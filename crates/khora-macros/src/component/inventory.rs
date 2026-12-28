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

//! The `inventory` registrations a derived component submits: its domain,
//! and the `ComponentRegistration` through which it is saved, loaded,
//! snapshotted and inspected by name.

use quote::{quote, ToTokens};

use super::attrs::ComponentAttrs;

/// Returns the domain registration of `name`, when it declares
/// `#[component(domain = …)]`; nothing otherwise.
pub(super) fn domain_registration(name: &syn::Ident, domain: Option<&syn::Ident>) -> impl ToTokens {
    match domain {
        Some(domain) => quote! {
            inventory::submit! {
                crate::ecs::ComponentDomainRegistration {
                    register: |world: &mut crate::ecs::World| {
                        world.register_component::<#name>(crate::ecs::SemanticDomain::#domain);
                    }
                }
            }
        },
        None => quote! {},
    }
}

/// Returns the `ComponentRegistration` of `name`, saved through its mirror `serializable_name`.
///
/// It carries `field_schema`, the schema the generated `traced_of` traces
/// once, the check `attrs` declare, and `merge`, a `FieldMerge` per field that
/// declares one.
pub(super) fn component_registration(
    name: &syn::Ident,
    serializable_name: &syn::Ident,
    attrs: &ComponentAttrs,
    merge: &[syn::Expr],
    field_schema: &impl ToTokens,
    traced_of: &syn::Ident,
) -> impl ToTokens {
    let provenance_ident = &attrs.provenance;
    let formerly = &attrs.formerly;
    let resumable = attrs.resumable;
    let resumes = match &attrs.resumes {
        Some(path) => quote! { ::core::option::Option::Some(#path) },
        None => quote! { ::core::option::Option::None },
    };
    let script_default = crate::script_fields::script_default(name);

    let (stage_check, registration_check) =
        crate::component_check::check_tokens(name, attrs.check.as_ref());
    quote! {
        // Auto-register this component for saves AND for the editor's
        // generic inspector — both through serde on the same Serializable
        // mirror, so anything tagged `#[component(skip)]` is omitted from both.
        inventory::submit! {
            crate::scene::ComponentRegistration {
                type_id: std::any::TypeId::of::<#name>(),
                type_name: stringify!(#name),
                shape: #field_schema,
                provenance: crate::ecs::ComponentProvenance::#provenance_ident,
                formerly: &[#(#formerly),*],
                resumable: #resumable,
                resumes: #resumes,
                column_to_record: |column, row, references| {
                    // By value so it works for any column layout (AoS or field-SoA).
                    let value = <#name as crate::ecs::component::Component>::clone_from_column(
                        column, row,
                    );
                    crate::scene::record::to_record(&<#serializable_name>::from(value), references)
                },
                stage: |record, references| {
                    let (s, mut report) = crate::scene::record::resolve::<#serializable_name>(
                        record, references,
                    )?;
                    let value = <#name>::from(s);
                    #stage_check
                    Ok(crate::scene::StagedComponent {
                        component: Box::new(crate::scene::StagedValue(value)),
                        report,
                    })
                },
                traced: #traced_of,
                column_to_snapshot: |column, row, out, references| {
                    let value = <#name as crate::ecs::component::Component>::clone_from_column(
                        column, row,
                    );
                    crate::scene::positional::to_positional(
                        &<#serializable_name>::from(value),
                        out,
                        references,
                    )
                },
                stage_snapshot: |bytes, references| {
                    let s = crate::scene::positional::from_positional::<#serializable_name>(
                        bytes, references,
                    )?;
                    Ok(crate::scene::StagedComponent {
                        component: Box::new(crate::scene::StagedValue(<#name>::from(s))),
                        report: Vec::new(),
                    })
                },
                create_default: |world, entity| {
                    // Reported, not swallowed: a caller told "attached" must
                    // find the component there.
                    world
                        .add_component(entity, <#name>::default())
                        .map(|_| ())
                        .map_err(|error| format!("{error:?}"))
                },
                to_json: |world, entity| {
                    world.clone_component::<#name>(entity).and_then(|c| {
                        crate::scene::inspector_json::to_json(&<#serializable_name>::from(c))
                    })
                },
                from_json: |world, entity, value| {
                    let s: #serializable_name = crate::scene::inspector_json::from_json(value)?;
                    let new_value = <#name>::from(s);
                    // Layout-agnostic write: update in place if present, else add.
                    if !world.set_component(entity, new_value.clone()) {
                        world.add_component(entity, new_value)
                            .map_err(|e| format!("{:?}", e))?;
                    }
                    Ok(())
                },
                remove: |world, entity| {
                    // Surgical single-component remove — preserves every
                    // other component on the entity (any domain).
                    match world.remove_component::<#name>(entity) {
                        Ok(_) => Ok(()),
                        Err(e) => Err(format!("{:?}", e)),
                    }
                },
                script_type: <#name as crate::ecs::component::Component>::script_type,
                script_default: #script_default,
                check: #registration_check,
                merge: &[#(#merge),*],
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use quote::{format_ident, quote, ToTokens};
    use syn::{parse_quote, DeriveInput};

    use super::{component_registration, ComponentAttrs};

    /// Returns the registration `input` submits, without its spaces.
    fn registration_of(input: &DeriveInput) -> String {
        let attrs = ComponentAttrs::of(input).expect("the keys are known");
        component_registration(
            &input.ident,
            &format_ident!("SerializableMass"),
            &attrs,
            &[],
            &quote! { SHAPE },
            &format_ident!("traced"),
        )
        .to_token_stream()
        .to_string()
        .replace(' ', "")
    }

    /// The path of `resumable = path` is what the registration asks; the
    /// flag asks nothing, and a component without the key is not resumed.
    #[test]
    fn the_registration_asks_the_path_resumable_names() {
        let asked = registration_of(&parse_quote! {
            #[component(resumable = Mass::moves)]
            struct Mass;
        });
        assert!(asked.contains("resumable:true,"), "{asked}");
        let resumes = asked
            .split_once("resumes:")
            .and_then(|(_, rest)| rest.split_once(','))
            .map(|(value, _)| value)
            .expect("the registration says what it asks");
        assert!(resumes.ends_with("Some(Mass::moves)"), "{resumes}");

        for (input, resumable) in [
            (
                parse_quote! {
                    #[component(resumable)]
                    struct Mass;
                },
                "resumable:true,",
            ),
            (parse_quote! { struct Mass; }, "resumable:false,"),
        ] {
            let plain = registration_of(&input);
            assert!(plain.contains(resumable), "{plain}");
            assert!(!plain.contains("Mass::moves"), "{plain}");
        }
    }
}
