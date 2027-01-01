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

//! `[Merge(…)]`, the attribute that says how a field merges when a save and its level both
//! changed it.
//!
//! See the book: reference/ergon.md, "Field attributes".

use khora_core::merge::MergeRule;

use crate::ast::{Attribute, Expr, Field, TypeRef};
use crate::bytecode::keys::type_name;
use crate::diagnostics::Diagnostic;

/// `[Merge(Relative)]`.
pub const MERGE: &str = "Merge";

/// Returns the rule `field`'s attribute gives, `None` for one [`report_merge`] refuses.
pub(super) fn merge_of(field: &Field) -> Option<MergeRule> {
    let mut attributes = field.attributes.iter();
    let attribute = attributes.find(|attribute| attribute.name == MERGE)?;
    rule_of(attribute).filter(|rule| applies_to(*rule, &field.ty))
}

/// Reports what is wrong with `attribute`, the `[Merge(…)]` of `field`.
pub(super) fn report_merge(
    field: &Field,
    attribute: &Attribute,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(rule) = rule_of(attribute) else {
        let refused = Diagnostic::error(
            "`[Merge(…)]` takes one rule: `Keep`, `Relative` or `Highest`",
            attribute.span,
        );
        diagnostics.push(refused.with_note(
            "`Relative` adds up what the game and the patch each added, `Highest` takes the greater, `Keep` the game's value whole",
        ));
        return;
    };
    if !applies_to(rule, &field.ty) {
        let refused = Diagnostic::error(
            format!("`[Merge({rule:?})]` applies to a number, a duration or an angle"),
            attribute.span,
        );
        diagnostics.push(refused.with_note(format!(
            "`{}` is a `{}`: a rule that computes takes an `int`, a `float`, a `Duration` or an `Angle`",
            field.name,
            type_name(&field.ty)
        )));
    }
}

/// Returns the rule `attribute` names, `None` unless it names one alone.
fn rule_of(attribute: &Attribute) -> Option<MergeRule> {
    let [Expr::Ident { name, .. }] = attribute.args.as_slice() else {
        return None;
    };
    match name.as_str() {
        "Keep" => Some(MergeRule::Keep),
        "Relative" => Some(MergeRule::Relative),
        "Highest" => Some(MergeRule::Highest),
        _ => None,
    }
}

/// Returns whether a field of type `ty` can merge by `rule`.
fn applies_to(rule: MergeRule, ty: &TypeRef) -> bool {
    let is_number = matches!(
        ty,
        TypeRef::Named { name, .. } if matches!(name.as_str(), "int" | "float" | "Duration" | "Angle")
    );
    rule == MergeRule::Keep || is_number
}
