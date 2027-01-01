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

use super::*;

fn decode(source: &str) -> ScriptModule {
    ScriptDecoder.load(source.as_bytes()).expect("decodes")
}

#[test]
fn a_module_keeps_its_source_verbatim() {
    let source = "fn void Main() { }\n";
    assert_eq!(decode(source).source, source);
}

#[test]
fn imports_are_listed_in_source_order() {
    let module = decode(
        r#"import "combat/damage.erg";
           import "ai/steering.erg";
           fn void Main() { }"#,
    );
    assert_eq!(module.imports, vec!["combat/damage.erg", "ai/steering.erg"]);
}

/// A file that imports the same module twice depends on it once, and the
/// asset system's dependency lists are deduplicated by contract.
#[test]
fn a_repeated_import_is_listed_once() {
    let module = decode(
        r#"import "shared.erg";
           import "shared.erg";
           fn void Main() { }"#,
    );
    assert_eq!(module.imports, vec!["shared.erg"]);
}

#[test]
fn a_module_with_no_imports_is_a_leaf() {
    assert!(decode("fn void Main() { }").imports.is_empty());
}

/// **Why it parses rather than searching for the word.** A dependency graph
/// built from a text scan would load a file nobody asked for.
#[test]
fn the_word_import_in_a_string_is_not_an_import() {
    let module = decode(r#"fn void Main() { Log("import \"ghost.erg\";"); }"#);
    assert!(module.imports.is_empty(), "got {:?}", module.imports);
}

#[test]
fn the_word_import_in_a_comment_is_not_an_import() {
    let module = decode(
        r#"// import "ghost.erg";
           fn void Main() { }"#,
    );
    assert!(module.imports.is_empty(), "got {:?}", module.imports);
}

/// **A syntax error still decodes**, so the editor can report it against
/// the file.
#[test]
fn a_file_that_does_not_parse_still_decodes() {
    let module = decode(
        r#"import "real.erg";
           fn void ( ) { }"#,
    );
    assert_eq!(module.imports, vec!["real.erg"], "recovered what it could");
    assert!(module.source.contains("fn void ( )"), "and kept the text");
}

/// What is refused is only what is not text at all.
#[test]
fn bytes_that_are_not_utf8_are_refused() {
    assert!(ScriptDecoder.load(&[0xff, 0xfe, 0x00]).is_err());
}
