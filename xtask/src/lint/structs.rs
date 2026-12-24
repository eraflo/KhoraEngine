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

//! Counts the fields of every struct with a body, for the struct size check.

use std::path::Path;

use super::allowlist::{add, Violations};
use super::code::{blank_literals, is_ident_char, strip_rust_comments};
use super::functions::cfg_test_item_ranges;
use super::modules::non_test_rust_files;
use super::tree::{rel, rust_src_roots};

/// Largest number of fields a non-test struct may hold.
pub const MAX_STRUCT_FIELDS: usize = 16;

/// A struct with a body, as the size check reads it.
#[derive(Debug, PartialEq, Eq)]
pub struct StructFields {
    /// 1-based line of the `struct` keyword.
    pub line: usize,
    /// The struct's name, without the `r#` of a raw identifier.
    pub name: String,
    /// How many fields it holds, named or not.
    pub fields: usize,
}

/// Counts the fields of every struct with a body in `text`, in order, at any
/// depth.
///
/// Not read: a name a macro builds (`struct $name`, `struct #name`), and
/// anything inside an item under `#[cfg(test)]`.
pub fn struct_fields(text: &str) -> Vec<StructFields> {
    const KEYWORD: [char; 6] = ['s', 't', 'r', 'u', 'c', 't'];
    let code = blank_literals(&strip_rust_comments(text));
    let chars: Vec<char> = code.chars().collect();
    let tests = cfg_test_item_ranges(&chars);
    let mut structs = Vec::new();
    let mut line = 1usize;
    for (at, &ch) in chars.iter().enumerate() {
        if ch == '\n' {
            line += 1;
        }
        let after = at + KEYWORD.len();
        // A `#` before it: the identifier `r#struct`, or a macro's `#struct`.
        let keyword = chars[at..].starts_with(&KEYWORD)
            && chars.get(after).is_some_and(|ch| ch.is_whitespace())
            && (at == 0 || !(is_ident_char(chars[at - 1]) || chars[at - 1] == '#'));
        if !keyword || tests.iter().any(|range| range.contains(&at)) {
            continue;
        }
        if let Some((name, fields)) = name_and_fields(&chars, after) {
            structs.push(StructFields { line, name, fields });
        }
    }
    structs
}

/// Collects, per non-test file under `root`, each struct of more than `max`
/// fields, keyed `<path>::<Name>`.
pub fn wide_struct_violations(root: &Path, max: usize) -> Violations {
    let mut violations = Violations::new();
    for src in rust_src_roots(root) {
        for (path, text) in non_test_rust_files(&src) {
            let path = rel(root, &path);
            for found in struct_fields(&text)
                .into_iter()
                .filter(|found| found.fields > max)
            {
                add(
                    &mut violations,
                    format!("{path}::{}", found.name),
                    format!(
                        "line {}: `struct {}` holds {} fields",
                        found.line, found.name, found.fields
                    ),
                );
            }
        }
    }
    violations
}

/// Reads the name and the field count of the struct whose keyword ends at `at`.
///
/// `None` for one without a body, or whose name a macro builds.
fn name_and_fields(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut at = at + chars[at..].iter().position(|ch| !ch.is_whitespace())?;
    if chars[at..].starts_with(&['r', '#']) {
        at += 2;
    }
    let name: String = chars[at..]
        .iter()
        .take_while(|&&ch| is_ident_char(ch))
        .collect();
    if name.is_empty() {
        return None;
    }
    at += name.chars().count();

    // Past the generics comes the body, or the `where` clause before it,
    // whose bounds may hold parentheses (`F: Fn(u8)`).
    let mut open = next_at_level(chars, at, &['{', '(', ';', 'w'])?;
    if chars[open] == 'w' {
        open = next_at_level(chars, open, &['{', ';'])?;
    }
    let close = match chars[open] {
        '{' => '}',
        '(' => ')',
        _ => return None,
    };
    let mut fields = 0usize;
    let mut from = open + 1;
    loop {
        let end = next_at_level(chars, from, &[',', close])?;
        // Nothing stands between a trailing comma and the closing bracket.
        if chars[from..end].iter().any(|ch| !ch.is_whitespace()) {
            fields += 1;
        }
        if chars[end] == close {
            return Some((name, fields));
        }
        from = end + 1;
    }
}

/// Returns where the first of `wanted` stands from `from` on, outside every
/// bracket and angle opened since.
///
/// `None` when a bracket opened before `from` closes first. Between brackets a
/// `<` may compare or shift, so angles are read outside them only.
fn next_at_level(chars: &[char], from: usize, wanted: &[char]) -> Option<usize> {
    let mut brackets = 0usize;
    let mut angles = 0usize;
    for (at, &ch) in chars.iter().enumerate().skip(from) {
        if brackets == 0 && angles == 0 && wanted.contains(&ch) {
            return Some(at);
        }
        match ch {
            '(' | '[' | '{' => brackets += 1,
            ')' | ']' | '}' => brackets = brackets.checked_sub(1)?,
            '<' if brackets == 0 => angles += 1,
            // The `>` of `->` closes nothing.
            '>' if brackets == 0 && chars[at - 1] != '-' => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    None
}
