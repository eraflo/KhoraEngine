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

//! The change feed: what is announced, taken, inherited and being reloaded.

use std::collections::HashSet;

use khora_core::asset::AssetUUID;

use crate::asset::asset_service::change_feed::ChangeFeed;
use crate::asset::watching::change::{AssetChanged, CHANGE_BACKLOG};

fn asset(name: &str) -> AssetUUID {
    AssetUUID::new_v5(name)
}

fn assets(names: &[&str]) -> HashSet<AssetUUID> {
    names.iter().map(|name| asset(name)).collect()
}

/// Announces one more asset than the feed's channel holds; returns them all.
fn overflow(feed: &ChangeFeed) -> HashSet<AssetUUID> {
    let changed: HashSet<AssetUUID> = (0..=CHANGE_BACKLOG)
        .map(|index| asset(&index.to_string()))
        .collect();
    for uuid in &changed {
        feed.announce(*uuid);
    }
    changed
}

#[test]
fn an_asset_changed_twice_before_a_take_is_taken_once() {
    let feed = ChangeFeed::default();

    feed.announce(asset("a"));
    feed.announce(asset("b"));
    feed.announce(asset("a"));

    assert_eq!(feed.channel().len(), 2, "a waiting change covers the next");
    assert_eq!(feed.take(&HashSet::new()), assets(&["a", "b"]));
    assert!(feed.take(&HashSet::new()).is_empty(), "taken once");
}

#[test]
fn an_asset_changed_again_after_a_take_is_taken_again() {
    let feed = ChangeFeed::default();
    feed.announce(asset("a"));
    feed.take(&HashSet::new());

    feed.announce(asset("a"));

    assert_eq!(feed.channel().drain(), [AssetChanged(asset("a"))]);
}

#[test]
fn a_take_without_an_overflow_names_the_changed_assets_only() {
    let feed = ChangeFeed::default();
    feed.inherit(&ChangeFeed::default(), &assets(&["inherited"]));
    feed.take(&HashSet::new());

    feed.announce(asset("a"));

    assert_eq!(feed.take(&assets(&["a", "served"])), assets(&["a"]));
}

#[test]
fn a_feed_filled_to_its_backlog_has_lost_nothing() {
    let feed = ChangeFeed::default();
    for index in 0..CHANGE_BACKLOG {
        feed.announce(asset(&index.to_string()));
    }
    // A change that waits already takes no more room.
    feed.announce(asset("0"));

    let taken = feed.take(&assets(&["served"]));

    assert_eq!(taken.len(), CHANGE_BACKLOG);
    assert!(!taken.contains(&asset("served")));
}

#[test]
fn an_overflow_names_every_asset_served_or_inherited_once() {
    let feed = ChangeFeed::default();
    feed.inherit(&ChangeFeed::default(), &assets(&["inherited"]));
    feed.take(&HashSet::new());
    let mut served = overflow(&feed);
    served.insert(asset("unchanged"));

    let taken = feed.take(&served);

    let mut expected = served.clone();
    expected.insert(asset("inherited"));
    assert_eq!(taken.len(), expected.len());
    assert!(taken == expected, "every asset served or inherited");
    assert!(feed.take(&served).is_empty(), "named once");
    assert!(
        feed.is_inherited(&asset("inherited")),
        "naming it is not decoding it"
    );
}

#[test]
fn inheriting_announces_what_the_outgoing_service_served_or_inherited() {
    let outgoing = ChangeFeed::default();
    outgoing.inherit(&ChangeFeed::default(), &assets(&["older"]));
    outgoing.take(&HashSet::new());
    outgoing.announce(asset("changed there"));
    let feed = ChangeFeed::default();

    feed.inherit(&outgoing, &assets(&["served"]));

    assert!(feed.is_inherited(&asset("older")));
    assert!(feed.is_inherited(&asset("served")));
    assert!(!feed.is_inherited(&asset("changed there")));
    assert_eq!(feed.take(&HashSet::new()), assets(&["older", "served"]));
    assert!(
        outgoing.is_inherited(&asset("older")),
        "it keeps what it had"
    );
    assert!(!outgoing.is_inherited(&asset("served")));
    assert_eq!(
        outgoing.take(&HashSet::new()),
        assets(&["changed there"]),
        "nothing is announced on its own channel"
    );
}

#[test]
fn a_second_inheritance_adds_to_the_first() {
    let feed = ChangeFeed::default();

    feed.inherit(&ChangeFeed::default(), &assets(&["first"]));
    feed.inherit(&ChangeFeed::default(), &assets(&["second"]));

    assert!(feed.is_inherited(&asset("first")));
    assert!(feed.is_inherited(&asset("second")));
}

/// An inheritance larger than the channel is still named whole.
#[test]
fn an_inheritance_past_the_backlog_is_named_whole() {
    let feed = ChangeFeed::default();
    let served: HashSet<AssetUUID> = (0..=CHANGE_BACKLOG)
        .map(|index| asset(&index.to_string()))
        .collect();

    feed.inherit(&ChangeFeed::default(), &served);

    let taken = feed.take(&HashSet::new());
    assert_eq!(taken.len(), served.len());
    assert!(taken == served, "each inherited asset is named");
}

#[test]
fn an_asset_this_service_decoded_is_not_inherited() {
    let feed = ChangeFeed::default();
    feed.inherit(
        &ChangeFeed::default(),
        &assets(&["decoded here", "not yet"]),
    );
    feed.take(&HashSet::new());

    feed.disinherit(&asset("decoded here"));

    assert!(!feed.is_inherited(&asset("decoded here")));
    assert!(feed.is_inherited(&asset("not yet")));
    overflow(&feed);
    let taken = feed.take(&HashSet::new());
    assert!(!taken.contains(&asset("decoded here")));
    assert!(taken.contains(&asset("not yet")));
}

#[test]
fn reloading_assets_accumulate_until_they_are_taken() {
    let mut feed = ChangeFeed::default();
    assert!(feed.take_reloading().is_empty());

    feed.keep_reloading(assets(&["a", "b"]));
    feed.keep_reloading(assets(&["b", "c"]));

    assert_eq!(feed.take_reloading(), assets(&["a", "b", "c"]));
    assert!(feed.take_reloading().is_empty());
}
