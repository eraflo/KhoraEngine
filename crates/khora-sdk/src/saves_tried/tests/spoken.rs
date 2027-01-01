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

//! A trial is heard whatever else the game prints, and whatever the save is called.

use std::io::{self, Write};

use khora_io::asset::signing::PackKey;

use super::{assert_says_nothing, one_answer, try_save, Game, Today, Version, HOUSE};

/// An output another thread of the game prints to as well: each write is whole, as the standard
/// output's are, and that thread gets its turn after each.
#[derive(Default)]
struct Shared(Vec<u8>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        self.0.extend_from_slice(b"loading... ");
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write_fmt(&mut self, said: std::fmt::Arguments<'_>) -> io::Result<()> {
        self.0.extend_from_slice(said.to_string().as_bytes());
        self.0.extend_from_slice(b"loading... ");
        Ok(())
    }
}

/// **A game that prints without ending its lines, from a thread of its own, hides no answer.**
#[test]
fn a_game_printing_from_another_thread_hides_no_answer() {
    let version = Version::default().with_level(HOUSE, &[(1, "Tree", 1.0)]);
    let today = Today::pack("trial-two-threads", &version);
    let save = today.keep("slot.ksave", &version.save(&mut version.at_home()));
    let key: Option<PackKey> = Some(today.game.pack_key());
    let mut out = Shared::default();

    let tried = try_save::<Game>(&today.exe_dir, key, &save, &mut out);

    tried.expect("the trial goes to its end");
    assert_says_nothing(&one_answer(&out.0));
}

/// **A save is tried whatever its name**, which is told as it is: spaces, accents, an extension in
/// capitals.
#[test]
fn a_save_is_tried_whatever_its_name() {
    let version = Version::default().with_level(HOUSE, &[(1, "Tree", 1.0)]);
    let today = Today::pack("trial names été", &version);
    let save = version.save(&mut version.at_home());
    for name in ["Été à la mer.ksave", "SLOT 1.KSAVE", "日本.ksave"] {
        let tried = today.answer::<Game>(&today.keep(name, &save));

        assert_eq!(tried.name, name);
        assert_says_nothing(&tried);
    }
}
