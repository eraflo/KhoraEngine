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

//! What a source is refused for, and where.

use std::ops::Range;

use khora_script::{check, lex, parse, CompileOutcome, Diagnostic};

use super::{compile_source, compile_with_engine, importing_engine};

/// Returns what `diagnostic` tells its reader: its message and its note.
pub fn said(diagnostic: &Diagnostic) -> String {
    format!(
        "{} | {}",
        diagnostic.message,
        diagnostic.note.as_deref().unwrap_or_default()
    )
}

/// Returns what `diagnostic` underlines in `source`.
pub fn underlined<'s>(source: &'s str, diagnostic: &Diagnostic) -> &'s str {
    source
        .get(diagnostic.span.start as usize..diagnostic.span.end as usize)
        .unwrap_or("<out of the file>")
}

/// Returns what each of `diagnostics` says, and what it underlines in `source`.
pub fn listed<'d>(
    source: &str,
    diagnostics: impl IntoIterator<Item = &'d Diagnostic>,
) -> Vec<String> {
    diagnostics
        .into_iter()
        .map(|d| format!("{} @ {:?}", said(d), underlined(source, d)))
        .collect()
}

/// Returns the errors among what `outcome` reported.
pub fn errors(outcome: &CompileOutcome) -> Vec<&Diagnostic> {
    outcome
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .collect()
}

/// Returns everything the type checker alone says of `source`, which lexes
/// and parses with nothing to say.
pub fn checked(source: &str) -> Vec<Diagnostic> {
    let lexed = lex(source);
    assert!(
        lexed.diagnostics.is_empty(),
        "{source}\n{:?}",
        lexed.diagnostics
    );
    let parsed = parse(lexed.tokens);
    assert!(
        parsed.diagnostics.is_empty(),
        "{source}\n{:?}",
        parsed.diagnostics
    );
    check(&parsed.module).diagnostics
}

/// Returns the errors the type checker alone finds in `source`.
pub fn check_errors(source: &str) -> Vec<Diagnostic> {
    checked(source)
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect()
}

/// Returns the errors `source` was refused for; panics when it compiled.
pub fn refusals(source: &str, outcome: &CompileOutcome) -> Vec<Diagnostic> {
    assert!(
        !outcome.succeeded(),
        "should be refused, and compiled:\n{source}"
    );
    errors(outcome).into_iter().cloned().collect()
}

/// Returns whether `diagnostic` says every one of `fragments`; `a|b` is
/// either of the two.
pub fn says(diagnostic: &Diagnostic, fragments: &[&str]) -> bool {
    let text = said(diagnostic);
    fragments
        .iter()
        .all(|fragment| fragment.split('|').any(|either| text.contains(either)))
}

/// Returns the error `source`, the one module of its project, is refused for
/// that [`says`] `fragments`.
pub fn refused_saying(source: &str, fragments: &[&str]) -> Diagnostic {
    refusal(source, &compile_source(source), fragments)
}

/// Returns the error `source`, the one module of its project, is refused for
/// that [`says`] `fragments` within the first `place` it writes.
pub fn refused_at(source: &str, place: &str, fragments: &[&str]) -> Diagnostic {
    refusal_at(source, &compile_source(source), place, fragments)
}

/// Returns the error of `outcome`, what compiling `source` gave, that
/// [`says`] `fragments`.
pub fn refusal(source: &str, outcome: &CompileOutcome, fragments: &[&str]) -> Diagnostic {
    let found = refusals(source, outcome);
    let refusal = found.iter().find(|d| says(d, fragments)).cloned();
    refusal.unwrap_or_else(|| {
        panic!(
            "expected a refusal of\n{source}\nsaying {fragments:?}; got {:?}",
            listed(source, &found)
        )
    })
}

/// Returns the error of `outcome`, what compiling `source` gave, that
/// [`says`] `fragments` within the first `place` of `source`.
fn refusal_at(
    source: &str,
    outcome: &CompileOutcome,
    place: &str,
    fragments: &[&str],
) -> Diagnostic {
    let written = range_of(source, place);
    let found = refusals(source, outcome);
    let refusal = found
        .iter()
        .find(|d| says(d, fragments) && within(d, &written))
        .cloned();
    refusal.unwrap_or_else(|| {
        panic!(
            "expected a refusal of\n{source}\nsaying {fragments:?} at `{place}`; got {:?}",
            listed(source, &found)
        )
    })
}

/// Returns the error `main`, which imports the engine's module `engine`, is
/// refused for that [`says`] `fragments`.
pub fn refused_with_engine(engine: &str, main: &str, fragments: &[&str]) -> Diagnostic {
    let outcome = compile_with_engine(engine, main, &[]);
    refusal(&importing_engine(main), &outcome, fragments)
}

/// Returns the error [`refused_with_engine`] gives, among those within the
/// first `place` of what `main` is compiled as.
pub fn refused_at_with_engine(
    engine: &str,
    main: &str,
    place: &str,
    fragments: &[&str],
) -> Diagnostic {
    let outcome = compile_with_engine(engine, main, &[]);
    refusal_at(&importing_engine(main), &outcome, place, fragments)
}

/// Returns the error [`refused_with_engine`] gives, among those underlining
/// `snippet` or more; `a|b` is either of the two.
pub fn refused_around_with_engine(
    engine: &str,
    main: &str,
    snippet: &str,
    fragments: &[&str],
) -> Diagnostic {
    let source = importing_engine(main);
    let found = refusals(&source, &compile_with_engine(engine, main, &[]));
    let around = |d: &Diagnostic| {
        let text = underlined(&source, d);
        snippet.split('|').any(|either| text.contains(either))
    };
    let refusal = found
        .iter()
        .find(|d| says(d, fragments) && around(d))
        .cloned();
    refusal.unwrap_or_else(|| {
        panic!(
            "expected a refusal of\n{source}\nsaying {fragments:?} at `{snippet}`; got {:?}",
            listed(&source, &found)
        )
    })
}

/// Returns the byte range of the first `place` in `source`.
pub fn range_of(source: &str, place: &str) -> Range<u32> {
    let start = source
        .find(place)
        .unwrap_or_else(|| panic!("{place:?} is written in\n{source}"));
    start as u32..(start + place.len()) as u32
}

/// Returns whether `diagnostic` underlines something, all of it in `range`.
pub fn within(diagnostic: &Diagnostic, range: &Range<u32>) -> bool {
    let span = diagnostic.span;
    span.start < span.end && range.start <= span.start && span.end <= range.end
}

/// Asserts that each of `sources` compiles, naming every one that does not.
pub fn assert_all_accepted(sources: &[&str]) {
    let wrong: Vec<String> = sources
        .iter()
        .filter_map(|source| {
            let outcome = compile_source(source);
            let found = listed(source, errors(&outcome));
            (!outcome.succeeded()).then(|| format!("expected\n{source}\nto compile, got {found:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// Asserts that the type checker refuses each of `sources`, naming every one
/// it does not.
pub fn assert_all_refused(sources: &[&str]) {
    let cases: Vec<(&str, &[&str])> = sources.iter().map(|source| (*source, &[][..])).collect();
    assert_all_refused_saying(&cases);
}

/// Asserts that the type checker refuses each source with one error that
/// [`says`] its fragments, naming every one it does not.
pub fn assert_all_refused_saying(cases: &[(&str, &[&str])]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(source, fragments)| {
            let found = check_errors(source);
            (!found.iter().any(|d| says(d, fragments))).then(|| {
                let found = listed(source, &found);
                format!("expected\n{source}\nto be refused saying {fragments:?}, got {found:?}")
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
