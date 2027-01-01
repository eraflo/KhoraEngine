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

//! The keys that say how a field merges: `merge`, `tolerance` and `whole`.

use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::parse_quote;

use super::keys::{self, Keys};

/// The keys this module reads, in the order an error names them.
const MERGE_KEYS: &[&str] = &["merge", "tolerance", "whole"];

/// The rules `merge = "…"` takes, each with its `MergeRule` variant; the default first.
const RULES: &[(&str, &str)] = &[
    ("keep", "Keep"),
    ("relative", "Relative"),
    ("highest", "Highest"),
];

/// How one field merges, as its keys say it.
#[derive(Default)]
pub(super) struct MergeKeys {
    /// The `MergeRule` variant `merge = "…"` names.
    rule: Option<&'static str>,
    /// `tolerance = <float>`.
    tolerance: Option<f64>,
    /// `whole`.
    whole: bool,
}

impl MergeKeys {
    /// Reads `key`, one of the three, at `meta`.
    ///
    /// # Errors
    ///
    /// On the key when it lacks its value or takes none, on the value when it
    /// names no rule or is not a positive, finite float.
    pub(super) fn read(&mut self, key: &str, meta: &ParseNestedMeta) -> syn::Result<()> {
        match key {
            "merge" => self.rule = Some(rule(meta)?),
            "tolerance" => self.tolerance = Some(tolerance(meta)?),
            _ => {
                keys::flag(meta, key)?;
                self.whole = true;
            }
        }
        Ok(())
    }

    /// Refuses the keys among `keys` that `field` cannot hold; `skip` says it is not saved.
    ///
    /// # Errors
    ///
    /// On a key of a tuple or a skipped field, and on a `merge` beside `whole`.
    pub(super) fn check(&self, keys: &Keys, field: &syn::Field, skip: bool) -> syn::Result<()> {
        for key in MERGE_KEYS {
            let Some(path) = keys.written(key) else {
                continue;
            };
            let refused = if skip {
                format!("a skipped field is not saved: `{key}` has nothing to compare")
            } else if field.ident.is_none() {
                format!("a tuple field has no name: `{key}` has no field to name")
            } else if self.whole && *key == "merge" {
                "a `whole` field is kept whole: `merge` has nothing to merge".to_owned()
            } else {
                continue;
            };
            return Err(syn::Error::new_spanned(path, refused));
        }
        Ok(())
    }

    /// Returns the `FieldMerge` of `field`, `None` when it declares no key and is no list.
    ///
    /// A list with no `merge` nor `whole` merges by its elements.
    /// The bounds a rule or a tolerance puts on the field's type are written
    /// with that type's own tokens, so an unmet one points at the field.
    pub(super) fn field_merge(&self, field: &syn::Field) -> Option<syn::Expr> {
        let is_list = !self.whole && is_list(&field.ty);
        if self.rule.is_none() && self.tolerance.is_none() && !self.whole && !is_list {
            return None;
        }
        let name = field.ident.as_ref()?.unraw().to_string();
        let ty = &field.ty;
        let default = if is_list { "List" } else { "Keep" };
        let rule = self.rule.unwrap_or(default);
        let range = if matches!(rule, "Keep" | "List") {
            quote! { ::core::option::Option::None }
        } else {
            quote! { <#ty as ::khora_core::merge::MergeNumber>::RANGE }
        };
        let rule = format_ident!("{rule}");
        let tolerance = match self.tolerance {
            Some(tolerance) => quote! { {
                const fn measured<T: ::khora_core::merge::Tolerated>(tolerance: f64) -> f64 {
                    tolerance
                }
                measured::<#ty>(#tolerance)
            } },
            None => quote! { 0.0 },
        };
        let whole = self.whole;
        Some(parse_quote! {
            crate::scene::FieldMerge {
                field: #name,
                rule: ::khora_core::merge::MergeRule::#rule,
                tolerance: #tolerance,
                whole: #whole,
                range: #range,
            }
        })
    }
}

/// Returns whether `ty` is written as a `Vec` of values; one of bytes is a single value.
fn is_list(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(of) = &last.arguments else {
        return false;
    };
    let is_bytes = matches!(
        of.args.first(),
        Some(syn::GenericArgument::Type(syn::Type::Path(item))) if item.path.is_ident("u8")
    );
    last.ident == "Vec" && !is_bytes
}

/// Returns the `MergeRule` variant the `merge = "…"` key in `meta` names.
///
/// # Errors
///
/// On the key when it has no string, on the string when it names no rule.
fn rule(meta: &ParseNestedMeta) -> syn::Result<&'static str> {
    let written: syn::LitStr =
        keys::value(meta, "merge", "a rule, a string", "merge = \"relative\"")?;
    RULES
        .iter()
        .find(|(name, _)| *name == written.value())
        .map(|(_, variant)| *variant)
        .ok_or_else(|| {
            syn::Error::new(
                written.span(),
                format!(
                    "unknown merge rule \"{}\": `merge` is \"keep\" (the default), \
                     \"relative\" or \"highest\"",
                    written.value()
                ),
            )
        })
}

/// Returns the value of the `tolerance = …` key in `meta`.
///
/// # Errors
///
/// On the key when it has no value, on the value when it is not a float
/// literal, positive and finite.
fn tolerance(meta: &ParseNestedMeta) -> syn::Result<f64> {
    let shape = "a float, positive and finite";
    let example = "tolerance = 0.001";
    let written: syn::Expr = keys::value(meta, "tolerance", shape, example)?;
    let literal = match &written {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Float(literal),
            ..
        }) => literal.base10_parse::<f64>().ok(),
        _ => None,
    };
    literal
        .filter(|tolerance| tolerance.is_finite() && *tolerance > 0.0)
        .ok_or_else(|| {
            syn::Error::new_spanned(&written, format!("`tolerance` takes {shape}: `{example}`"))
        })
}
