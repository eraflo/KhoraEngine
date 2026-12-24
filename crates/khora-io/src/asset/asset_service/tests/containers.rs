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

//! The containers: what is known of a file, open or closed, and when it is forgotten.

use std::any::Any;
use std::collections::HashSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;

use crate::asset::asset_service::containers::Containers;

fn asset(name: &str) -> AssetUUID {
    AssetUUID::new_v5(name)
}

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// Returns an opened value told apart from any other by `text`.
fn opened(text: &str) -> Arc<dyn Any + Send + Sync> {
    Arc::new(text.to_owned())
}

/// Returns the text of the value `file` is open as, if it is open.
fn open_as(containers: &Containers, file: &str) -> Option<String> {
    let opened = containers.opened(&asset(file))?;
    opened.downcast_ref::<String>().cloned()
}

fn parts_of(containers: &Containers, file: &str) -> HashSet<AssetUUID> {
    containers.parts(&asset(file)).copied().collect()
}

/// Returns the files reading `path`, whatever their order.
fn readers_of(containers: &Containers, path: &str) -> HashSet<AssetUUID> {
    let files = containers.reading(|read| read == path);
    let distinct: HashSet<AssetUUID> = files.iter().copied().collect();
    assert_eq!(distinct.len(), files.len(), "each file is named once");
    distinct
}

#[test]
fn an_unknown_file_is_not_open_and_has_no_parts() {
    let mut containers = Containers::default();

    assert!(containers.opened(&asset("hero")).is_none());
    assert!(parts_of(&containers, "hero").is_empty());
    assert_eq!(containers.holding(&asset("body")), None);
    assert!(containers.reading(|_| true).is_empty());
    assert!(!containers.close(&asset("hero")));
}

#[test]
fn an_open_file_shares_the_value_it_was_opened_as() {
    let mut containers = Containers::default();
    let value = opened("hero");

    containers.keep_open(asset("hero"), Arc::clone(&value), Vec::new());

    let shared = containers.opened(&asset("hero")).expect("hero is open");
    assert!(Arc::ptr_eq(&shared, &value));
    assert!(containers.opened(&asset("villain")).is_none());
}

#[test]
fn opening_a_file_again_replaces_its_value_and_its_reads() {
    let mut containers = Containers::default();
    containers.keep_open(asset("hero"), opened("first"), paths(&["old.bin"]));

    containers.keep_open(asset("hero"), opened("second"), paths(&["new.bin"]));

    assert_eq!(open_as(&containers, "hero").as_deref(), Some("second"));
    assert!(readers_of(&containers, "old.bin").is_empty());
    assert_eq!(
        readers_of(&containers, "new.bin"),
        HashSet::from([asset("hero")])
    );
}

#[test]
fn closing_a_file_keeps_its_parts_and_its_reads() {
    let mut containers = Containers::default();
    containers.keep_open(asset("hero"), opened("hero"), paths(&["hero.bin"]));
    containers.keep_open(asset("villain"), opened("villain"), Vec::new());
    containers.serve_part(asset("hero"), asset("body"));

    assert!(containers.close(&asset("hero")), "it was open");

    assert!(containers.opened(&asset("hero")).is_none());
    assert_eq!(
        parts_of(&containers, "hero"),
        HashSet::from([asset("body")])
    );
    assert_eq!(containers.holding(&asset("body")), Some(asset("hero")));
    assert_eq!(
        readers_of(&containers, "hero.bin"),
        HashSet::from([asset("hero")])
    );
    assert_eq!(open_as(&containers, "villain").as_deref(), Some("villain"));
    assert!(!containers.close(&asset("hero")), "it is closed already");
}

#[test]
fn recording_the_reads_of_a_file_replaces_the_former_ones() {
    let mut containers = Containers::default();
    containers.record_reads(asset("hero"), paths(&["old.bin", "kept.png"]));

    containers.record_reads(asset("hero"), paths(&["kept.png", "new.bin"]));

    assert!(readers_of(&containers, "old.bin").is_empty());
    let hero = HashSet::from([asset("hero")]);
    assert_eq!(readers_of(&containers, "kept.png"), hero);
    assert_eq!(readers_of(&containers, "new.bin"), hero);
    containers.record_reads(asset("hero"), Vec::new());
    assert!(containers.reading(|_| true).is_empty());
}

#[test]
fn recording_the_reads_of_a_file_neither_opens_nor_closes_it() {
    let mut containers = Containers::default();
    containers.keep_open(asset("hero"), opened("hero"), Vec::new());

    containers.record_reads(asset("hero"), paths(&["hero.bin"]));
    containers.record_reads(asset("villain"), paths(&["villain.bin"]));

    assert_eq!(open_as(&containers, "hero").as_deref(), Some("hero"));
    assert!(containers.opened(&asset("villain")).is_none());
}

#[test]
fn every_file_reading_an_accepted_path_is_found_open_or_not() {
    let mut containers = Containers::default();
    let shared = paths(&["skin.png", "shared.png"]);
    containers.keep_open(asset("open"), opened("open"), shared.clone());
    containers.keep_open(asset("closed"), opened("closed"), shared.clone());
    containers.close(&asset("closed"));
    containers.record_reads(asset("never opened"), shared);
    containers.record_reads(asset("other"), paths(&["other.png"]));

    let expected = HashSet::from([asset("open"), asset("closed"), asset("never opened")]);
    assert_eq!(readers_of(&containers, "shared.png"), expected);
    // A file two of whose paths are accepted is named once.
    let files = containers.reading(|path| path != "other.png");
    assert_eq!(files.len(), 3, "{files:?}");
    assert_eq!(files.into_iter().collect::<HashSet<_>>(), expected);
    assert!(readers_of(&containers, "unread.png").is_empty());
}

#[test]
fn a_part_served_again_is_one_part_of_its_file() {
    let mut containers = Containers::default();

    containers.serve_part(asset("hero"), asset("body"));
    containers.serve_part(asset("hero"), asset("skin"));
    containers.serve_part(asset("hero"), asset("body"));
    containers.serve_part(asset("villain"), asset("mask"));

    assert_eq!(containers.parts(&asset("hero")).count(), 2);
    assert_eq!(
        parts_of(&containers, "hero"),
        HashSet::from([asset("body"), asset("skin")])
    );
    assert_eq!(containers.holding(&asset("skin")), Some(asset("hero")));
    assert_eq!(containers.holding(&asset("mask")), Some(asset("villain")));
    assert_eq!(
        containers.holding(&asset("hero")),
        None,
        "a file is no part of itself"
    );
}

#[test]
fn a_part_is_found_in_its_file_until_it_is_forgotten() {
    let mut containers = Containers::default();
    containers.keep_open(asset("hero"), opened("hero"), paths(&["hero.bin"]));
    containers.serve_part(asset("hero"), asset("body"));
    containers.serve_part(asset("hero"), asset("skin"));
    containers.serve_part(asset("villain"), asset("mask"));

    containers.forget_part(&asset("body"));

    assert_eq!(
        parts_of(&containers, "hero"),
        HashSet::from([asset("skin")])
    );
    assert_eq!(containers.holding(&asset("body")), None);
    assert_eq!(containers.holding(&asset("mask")), Some(asset("villain")));
    assert_eq!(open_as(&containers, "hero").as_deref(), Some("hero"));
    assert_eq!(
        readers_of(&containers, "hero.bin"),
        HashSet::from([asset("hero")])
    );
}
