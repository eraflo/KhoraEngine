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

//! Finds the crates an exported macro names without going through `$crate`.

use super::code::{blank_literals, is_ident_char, strip_rust_comments};

/// Returns each line of an exported macro's body naming a crate its caller may not depend on.
///
/// Such a line names `inventory::`, `log::` or a `khora_*::` crate other than through
/// `$crate::`; it comes with its 1-based number and the crate named. Comments,
/// strings and macros without `#[macro_export]` are not read.
pub fn exported_macro_violations(source: &str) -> Vec<(usize, String)> {
    let code = blank_literals(&strip_rust_comments(source));
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(attribute) = code[from..].find("#[macro_export") {
        let exported = from + attribute;
        let Some(open) = code[exported..]
            .find("macro_rules!")
            .and_then(|at| Some(exported + at + code[exported + at..].find(['{', '(', '['])?))
        else {
            break;
        };
        let end = body_end(&code, open);
        for (at, name) in bare_crates(&code[open..end]) {
            let line = code[..open + at].matches('\n').count() + 1;
            found.push((line, name.to_owned()));
        }
        from = end;
    }
    found
}

/// Returns where the body opened by the bracket at `open` ends, or the end of `code`.
fn body_end(code: &str, open: usize) -> usize {
    let mut depth = 0usize;
    for (at, ch) in code[open..].char_indices() {
        match ch {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open + at;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// Returns each crate `body` names at the head of a path, with where: `inventory`, `log` or a `khora_*`.
fn bare_crates(body: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut rest = 0;
    while let Some(start) = body[rest..].find(is_ident_char).map(|at| rest + at) {
        let end = body[start..]
            .find(|ch| !is_ident_char(ch))
            .map_or(body.len(), |at| start + at);
        let name = &body[start..end];
        let a_crate = matches!(name, "inventory" | "log") || name.starts_with("khora_");
        if a_crate && body[end..].trim_start().starts_with("::") && opens_a_path(&body[..start]) {
            found.push((start, name));
        }
        rest = end;
    }
    found
}

/// Tells whether a name right after `before` is the first segment of its path.
///
/// It is not after another segment (`$crate::`, `<T as Trait>::`), nor in a
/// group of names after one (`$crate::{…}`), nor after a `$`, which makes it a
/// fragment of the macro.
fn opens_a_path(before: &str) -> bool {
    let before = before.trim_end();
    if before.ends_with('$') {
        return false;
    }
    let Some(head) = before.strip_suffix("::") else {
        return group_of(before).is_none_or(opens_a_path);
    };
    let arrow = head.ends_with("->") || head.ends_with("=>");
    arrow || !head.ends_with(|ch| is_ident_char(ch) || ch == '>')
}

/// Returns what comes before the group of names `before` ends in, if it ends in one (`path::{a, `).
fn group_of(before: &str) -> Option<&str> {
    if !before.ends_with(['{', ',']) {
        return None;
    }
    let mut depth = 0usize;
    for (at, ch) in before.char_indices().rev() {
        match ch {
            '}' | ')' | ']' => depth += 1,
            '{' | '(' | '[' if depth > 0 => depth -= 1,
            '{' => return Some(&before[..at]).filter(|head| head.trim_end().ends_with("::")),
            '(' | '[' => return None,
            _ => {}
        }
    }
    None
}
