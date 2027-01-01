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

//! The line a trial answers with, among those a game prints of its own.

use super::TriedSave;

fn written(tried: &TriedSave) -> String {
    let mut out = Vec::new();
    tried.write_to(&mut out).expect("memory is written");
    String::from_utf8(out).expect("a line is text")
}

/// Returns what the lines of `text` answer.
fn read(text: &str) -> Vec<TriedSave> {
    text.lines().filter_map(TriedSave::read).collect()
}

fn named(name: &str) -> TriedSave {
    TriedSave {
        name: name.to_owned(),
        ..TriedSave::default()
    }
}

/// **An answer is read as it was written**, whatever the texts in it hold, on a line of its own.
#[test]
fn an_answer_is_read_as_it_was_written() {
    let odd = "two\nlines, a \"quote\", a \\ and été\r\n";
    let tried = TriedSave {
        name: odd.to_owned(),
        refused: Some(odd.to_owned()),
        lost: vec![odd.to_owned(), String::new()],
        conflicts: vec!["khora-trial: ".to_owned()],
        to_check: vec!["checked".to_owned()],
    };
    for tried in [tried, named("slot 1.ksave"), TriedSave::default()] {
        let text = written(&tried);

        let line = text.strip_prefix('\n').and_then(|it| it.strip_suffix('\n'));
        let line = line.unwrap_or_else(|| panic!("a line of its own: {text:?}"));
        assert!(line.starts_with("khora-trial: "), "{text:?}");
        assert_eq!(line.lines().count(), 1, "{text:?}");
        assert_eq!(TriedSave::read(line), Some(tried));
    }
}

/// **What a game prints of its own is no answer**, one cut short or of another shape neither; nor
/// does it hide one, in the middle of a line or not.
#[test]
fn what_a_game_prints_of_its_own_is_passed_over() {
    let whole = written(&named("slot.ksave"));
    let cut = &whole.trim()[..whole.trim().len() - 2];
    for line in [
        "",
        "loading the textures",
        "{\"name\":\"slot.ksave\"}",
        "khora-trial",
        "khora-trial: ",
        "khora-trial: not json",
        "khora-trial: {\"Danced\":1}",
        "[INFO] the game says khora-trial: nothing",
        cut,
    ] {
        assert_eq!(TriedSave::read(line), None, "{line:?}");
    }
    for own in ["loading\nthe engine is ready\n", "loading... "] {
        assert_eq!(read(&format!("{own}{whole}{own}")), [named("slot.ksave")]);
    }
}
