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

//! The check that what a crate makes public is used by more than its tests.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use super::allowlist::{add, Violations};
use super::code::{blank_literals, is_ident_char, strip_rust_comments};
use super::functions::cfg_test_item_ranges;
use super::modules::non_test_rust_files;
use super::tree::{child_dirs, rel};

/// The crate of the doubles the tests share.
const DOUBLES: &str = "khora-testkit";

/// The words that may stand between `pub` and what an item is.
const QUALIFIERS: [&str; 3] = ["async", "unsafe", "extern"];

/// The words that open an item with a name.
const ITEMS: [&str; 7] = ["fn", "struct", "enum", "trait", "const", "static", "type"];

/// Collects each public item of `root`'s crates that no code outside the tests names.
///
/// Keyed `<path>::<name>`. It reads words, not types: an item that shares its
/// name with another counts as used. A re-export is no use, nor is a type's own
/// `impl`. The tests' shared doubles are tests. Not read: an item under
/// `#[cfg(test)]`, `fn main`, and a proc macro's entry point.
pub fn unused_public_violations(root: &Path) -> Violations {
    let members = child_dirs(&root.join("crates"))
        .into_iter()
        .chain(child_dirs(&root.join("examples")));
    let files: Vec<(String, String)> = members
        .filter(|member| !member.ends_with(DOUBLES))
        .map(|member| member.join("src"))
        .filter(|src| src.is_dir())
        .flat_map(|src| non_test_rust_files(&src))
        .map(|(path, text)| (rel(root, &path), shipped_code(&text)))
        .collect();

    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (_, code) in &files {
        for word in words_outside_use(code) {
            *counts.entry(word).or_default() += 1;
        }
        for (name, block) in impls(code) {
            let own = words_outside_use(&code[block]).filter(|word| *word == name);
            let count = counts.entry(name).or_default();
            // An `impl` inside another of the same type is read twice.
            *count = count.saturating_sub(own.count());
        }
    }
    let mut violations = Violations::new();
    for (path, code) in files.iter().filter(|(path, _)| path.starts_with("crates/")) {
        for (line, name) in public_items(code) {
            if counts.get(name) <= Some(&1) {
                add(
                    &mut violations,
                    format!("{path}::{name}"),
                    format!("line {line}: only tests use `{name}`, if anything does"),
                );
            }
        }
    }
    violations
}

/// Returns `text` with its comments, literals and test items blanked, lines kept.
fn shipped_code(text: &str) -> String {
    let mut chars: Vec<char> = blank_literals(&strip_rust_comments(text)).chars().collect();
    for range in cfg_test_item_ranges(&chars) {
        for ch in &mut chars[range] {
            if *ch != '\n' {
                *ch = ' ';
            }
        }
    }
    chars.into_iter().collect()
}

/// Lists the words of `code`, those of its `use` declarations left out.
fn words_outside_use(code: &str) -> impl Iterator<Item = &str> {
    let mut in_use = false;
    tokens(code).filter(move |token| {
        match *token {
            "use" => in_use = true,
            ";" => in_use = false,
            _ => return !in_use,
        }
        false
    })
}

/// Lists the `impl` blocks of `code`: the type each is of, and where it stands.
fn impls(code: &str) -> Vec<(&str, Range<usize>)> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let opening = line.trim_start();
        let opening = opening.strip_prefix("unsafe ").unwrap_or(opening);
        if !opening.starts_with("impl ") && !opening.starts_with("impl<") {
            continue;
        }
        let Some(open) = code[start..].find('{').map(|open| start + open) else {
            continue;
        };
        if let Some(name) = implemented(&code[start..open]) {
            found.push((name, start..block_end(code, open)));
        }
    }
    found
}

/// Returns the place just past the `}` closing the `{` at `open`, or the end.
fn block_end(code: &str, open: usize) -> usize {
    let mut depth = 0;
    for (at, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => continue,
        }
        if depth == 0 {
            return at + 1;
        }
    }
    code.len()
}

/// Returns the type an `impl` of header `header` is of, without its path and its generics.
fn implemented(header: &str) -> Option<&str> {
    let header = &header[..words_at(header, "where").next().unwrap_or(header.len())];
    // `for<'a>` opens a bound, and names no type.
    let of = words_at(header, "for")
        .filter(|at| !header[at + 3..].starts_with('<'))
        .last();
    let of = match of {
        Some(at) => &header[at + 3..],
        None => header.split_once("impl")?.1,
    };
    let mut depth = 0;
    let mut name = None;
    for (at, ch) in of.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => depth -= 1,
            _ if depth == 0 && is_ident_char(ch) => {
                let inside = at > 0 && of[..at].ends_with(is_ident_char);
                if !inside {
                    let end = of[at..].find(|ch| !is_ident_char(ch));
                    name = Some(&of[at..end.map_or(of.len(), |end| at + end)]);
                }
            }
            _ => {}
        }
    }
    name
}

/// Lists where `word` stands in `code`, whole.
fn words_at<'a>(code: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let places = code.match_indices(word).map(|(at, _)| at);
    places.filter(move |at| {
        !code[..*at].ends_with(is_ident_char) && !code[at + word.len()..].starts_with(is_ident_char)
    })
}

/// Lists the public items of `code` by line and name.
fn public_items(code: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut macro_entry = false;
    for (index, line) in code.lines().enumerate() {
        let declaration = line.trim_start();
        if declaration.starts_with("#[") {
            macro_entry |= declaration.contains("proc_macro");
            continue;
        }
        let Some(item) = declaration.strip_prefix("pub ") else {
            macro_entry &= declaration.is_empty();
            continue;
        };
        let words = item.split(|ch: char| !is_ident_char(ch));
        let mut words = words.filter(|word| !word.is_empty() && !QUALIFIERS.contains(word));
        let mut kind = words.next();
        let mut name = words.next();
        // `const fn`, where `const` opens no constant.
        if kind == Some("const") && matches!(name, Some("fn" | "unsafe")) {
            kind = name;
            name = words.next();
        }
        let named = name.filter(|name| *name != "main" && !macro_entry);
        if let (Some(_), Some(name)) = (kind.filter(|kind| ITEMS.contains(kind)), named) {
            found.push((index + 1, name));
        }
        macro_entry = false;
    }
    found
}

/// Splits `code` in its words and its semicolons, in order.
fn tokens(code: &str) -> impl Iterator<Item = &str> {
    code.split_inclusive(|ch: char| !is_ident_char(ch))
        .flat_map(|piece| {
            let word = piece.trim_end_matches(|ch: char| !is_ident_char(ch));
            // `use<'a>` in a signature lists what it captures, and declares nothing.
            let word = if piece == "use<" { "" } else { word };
            let end = piece.ends_with(';').then_some(";");
            [Some(word).filter(|word| !word.is_empty()), end]
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(code: &str) -> Vec<(usize, &str)> {
        public_items(code)
    }

    #[test]
    fn every_sort_of_public_item_is_read_with_its_line() {
        let code = "pub fn a() {}\npub const fn b() {}\npub const C: u8 = 0;\n\
                    pub struct D;\n    pub async fn e() {}\npub unsafe trait F {}\n\
                    pub type G<T> = T;\npub static H: u8 = 0;\npub enum I {}\n";

        assert_eq!(
            names(code),
            [
                (1, "a"),
                (2, "b"),
                (3, "C"),
                (4, "D"),
                (5, "e"),
                (6, "F"),
                (7, "G"),
                (8, "H"),
                (9, "I")
            ]
        );
    }

    #[test]
    fn what_is_no_public_item_is_not_read() {
        let code = "fn a() {}\npub(crate) fn b() {}\npub mod c;\npub use d::e;\n\
                    pub field: u8,\npub fn main() {}\n#[proc_macro_derive(X)]\npub fn f() {}\n";

        assert_eq!(names(code), []);
    }

    #[test]
    fn an_item_after_a_proc_macro_entry_is_read() {
        let code = "#[proc_macro]\npub fn entry() {}\npub fn other() {}\n";

        assert_eq!(names(code), [(3, "other")]);
    }

    #[test]
    fn a_re_export_is_no_use_and_what_follows_it_is() {
        let words: Vec<&str> = words_outside_use("pub use a::{b, c};\nlet d = b;").collect();

        assert_eq!(words, ["pub", "let", "d", "b"]);
    }

    #[test]
    fn comments_literals_and_test_items_are_no_use() {
        let code = shipped_code("// a\nlet s = \"b\";\n#[cfg(test)]\nmod tests { fn c() {} }\n");

        for gone in ["a", "b", "c"] {
            assert!(!tokens(&code).any(|word| word == gone), "{gone}: {code}");
        }
    }

    #[test]
    fn an_impl_is_of_its_type_and_ends_with_its_block() {
        let code = "impl<T: Into<u8>> a::Kept<T> where T: Copy {\n fn f() {}\n}\nfn g() {}\n\
                    unsafe impl Send for Other<'_> {}\n";

        let blocks: Vec<(&str, &str)> = impls(code)
            .into_iter()
            .map(|(name, block)| (name, &code[block]))
            .collect();

        assert_eq!(blocks[0].0, "Kept");
        assert!(blocks[0].1.ends_with("fn f() {}\n}"), "{blocks:?}");
        assert_eq!(blocks[1], ("Other", "unsafe impl Send for Other<'_> {}"));
    }

    #[test]
    fn a_capture_list_opens_no_use_declaration() {
        let code = "fn a() -> impl Iterator<Item = u8> + use<> {\n    b().into_iter()\n}\n";

        assert!(words_outside_use(code).any(|word| word == "b"), "{code}");
    }

    #[test]
    fn an_impl_whose_where_stands_on_its_own_line_is_of_its_type() {
        let code = "impl<T> Kept<T>\nwhere\n    T: Bound,\n{\n}\n\
                    impl<T> Drop for Other<T>\nwhere\n    T: Bound,\n{\n}\n";

        let of: Vec<&str> = impls(code).into_iter().map(|(name, _)| name).collect();

        assert_eq!(of, ["Kept", "Other"]);
    }
}
