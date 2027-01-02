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

//! The decode queue: what is filed, what is out, and what a change does to both.

use std::any::TypeId;
use std::sync::Arc;

use khora_core::asset::{AssetUUID, DecodeRequest};
use khora_core::event::{Channel, WhenFull};

use crate::asset::asset_service::decode_queue::DecodeQueue;
use crate::asset::asset_service::{Key, REQUEST_BACKLOG};
use crate::asset::watching::generations::Generations;

/// One type an asset is decoded as.
struct Mesh;
/// Another type the same asset is decoded as.
struct Material;

fn asset(name: &str) -> AssetUUID {
    AssetUUID::new_v5(name)
}

fn mesh(name: &str) -> Key {
    (asset(name), TypeId::of::<Mesh>())
}

fn material(name: &str) -> Key {
    (asset(name), TypeId::of::<Material>())
}

/// Takes the requests filed on `channel`, by key, in the order they were filed.
fn filed_on(channel: &Channel<DecodeRequest>) -> Vec<Key> {
    let requests = channel.drain().into_iter();
    requests.map(|asked| (asked.uuid, asked.type_id)).collect()
}

/// Files `key` and takes its request off the queue's channel.
fn file_and_take(queue: &mut DecodeQueue, key: Key) -> DecodeRequest {
    queue.file(key);
    let mut requests = queue.requests().drain();
    assert_eq!(requests.len(), 1, "one decode is filed: {requests:?}");
    requests.remove(0)
}

/// Returns whether the decode of `request`, which read its asset's file, may be installed.
fn installs(generations: &Generations, request: &DecodeRequest) -> bool {
    generations.none_changed_since([request.uuid], request.generation)
}

/// Notes, as a lease does, that the decode of `key`, filed at the counter's present value, was turned down.
fn turn_down(queue: &DecodeQueue, key: Key) {
    let generations = queue.generations();
    generations.abandon(key.0, key.1, generations.now());
}

/// Notes, as its lease does, that the decode of `request` was turned down.
fn turn_down_request(generations: &Generations, request: &DecodeRequest) {
    generations.abandon(request.uuid, request.type_id, request.generation);
}

#[test]
fn an_empty_queue_has_nothing_out_and_wants_no_reconcile() {
    let mut queue = DecodeQueue::default();

    assert!(!queue.is_out(&mesh("a")));
    assert!(queue.requests().is_empty());
    assert!(!queue.take_reconcile());
}

#[test]
fn a_decode_that_is_out_is_not_filed_again() {
    let mut queue = DecodeQueue::default();

    queue.file(mesh("a"));
    queue.file(mesh("a"));

    assert_eq!(filed_on(&queue.requests()), [mesh("a")]);
    assert!(queue.is_out(&mesh("a")));
    // Its request taken off the channel, the decode is still out.
    queue.file(mesh("a"));
    assert!(queue.requests().is_empty());
    assert!(!queue.take_reconcile(), "it is still to come");
}

#[test]
fn an_asset_asked_as_another_type_is_another_decode() {
    let mut queue = DecodeQueue::default();

    queue.file(mesh("a"));
    assert!(!queue.is_out(&material("a")));
    queue.file(material("a"));

    assert_eq!(filed_on(&queue.requests()), [mesh("a"), material("a")]);
    queue.came_back(&mesh("a"));
    assert!(!queue.is_out(&mesh("a")));
    assert!(queue.is_out(&material("a")), "only the mesh came back");
}

#[test]
fn a_decode_that_came_back_is_filed_again() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));

    queue.came_back(&mesh("a"));

    assert!(!queue.is_out(&mesh("a")));
    file_and_take(&mut queue, mesh("a"));
    assert!(queue.is_out(&mesh("a")));
}

#[test]
fn a_decode_turned_down_is_filed_again_once() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));
    file_and_take(&mut queue, material("a"));

    turn_down(&queue, mesh("a"));
    queue.file(material("a"));
    assert!(
        queue.requests().is_empty(),
        "the material was not turned down"
    );
    file_and_take(&mut queue, mesh("a"));

    assert!(queue.is_out(&mesh("a")));
    queue.file(mesh("a"));
    assert!(queue.requests().is_empty(), "the new decode is out");
}

/// A decode turned down after it came back does not have its next one filed twice.
#[test]
fn filing_a_decode_forgets_it_was_turned_down_even_when_none_was_out() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));
    turn_down(&queue, mesh("a"));
    queue.came_back(&mesh("a"));

    file_and_take(&mut queue, mesh("a"));

    queue.file(mesh("a"));
    assert!(queue.requests().is_empty(), "one decode is out already");
    assert!(!queue.take_reconcile(), "the decode out is still to come");
}

#[test]
fn a_request_carries_the_counter_s_present_value() {
    let mut queue = DecodeQueue::default();
    let first = file_and_take(&mut queue, mesh("a"));
    assert_eq!(first.generation, queue.generations().now());

    queue.outdate(&asset("elsewhere"));
    queue.outdate(&asset("elsewhere"));
    let second = file_and_take(&mut queue, mesh("b"));

    assert_eq!(second.generation, queue.generations().now());
    assert!(second.generation > first.generation);
}

#[test]
fn a_full_backlog_refuses_a_decode_and_wants_a_reconcile() {
    let mut queue = DecodeQueue::default();
    for index in 0..REQUEST_BACKLOG {
        queue.file(mesh(&index.to_string()));
    }
    assert_eq!(queue.requests().len(), REQUEST_BACKLOG);
    assert!(!queue.take_reconcile(), "every decode so far had room");

    queue.file(mesh("late"));

    assert!(!queue.is_out(&mesh("late")));
    assert!(queue.is_out(&mesh("0")), "those filed before stay out");
    assert!(queue.take_reconcile());
    let filed = filed_on(&queue.requests());
    assert_eq!(filed.len(), REQUEST_BACKLOG);
    assert!(!filed.contains(&mesh("late")));
    // Room made, it is filed as if never asked for.
    assert_eq!(file_and_take(&mut queue, mesh("late")).uuid, asset("late"));
    assert!(queue.is_out(&mesh("late")));
}

#[test]
fn a_decode_turned_down_and_refused_by_a_full_backlog_is_not_out() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));
    for index in 0..REQUEST_BACKLOG {
        queue.file(mesh(&index.to_string()));
    }

    turn_down(&queue, mesh("a"));
    queue.file(mesh("a"));

    assert!(!queue.is_out(&mesh("a")));
    assert!(queue.take_reconcile());
}

#[test]
fn a_changed_file_outdates_the_decodes_filed_before_and_leaves_them_out() {
    let mut queue = DecodeQueue::default();
    let before = file_and_take(&mut queue, mesh("a"));
    let other = file_and_take(&mut queue, mesh("b"));
    let generations = queue.generations();
    assert!(installs(&generations, &before), "nothing changed yet");

    queue.outdate(&asset("a"));

    assert!(!installs(&generations, &before));
    assert!(installs(&generations, &other), "another asset's holds");
    assert!(queue.is_out(&mesh("a")));
    queue.file(mesh("a"));
    assert!(
        queue.requests().is_empty(),
        "it is out until its lease turns it down"
    );
    assert!(!queue.take_reconcile(), "a changed file alone wants none");
    let after = file_and_take(&mut queue, material("a"));
    assert!(
        installs(&generations, &after),
        "one filed after the change holds"
    );
}

#[test]
fn outdating_everything_leaves_no_decode_out_nor_installed() {
    let mut queue = DecodeQueue::default();
    let first = file_and_take(&mut queue, mesh("a"));
    let second = file_and_take(&mut queue, material("b"));
    let generations = queue.generations();
    let never_filed = generations.of(&asset("never filed"));

    queue.outdate_all();

    assert!(!queue.is_out(&mesh("a")));
    assert!(!queue.is_out(&material("b")));
    assert!(!installs(&generations, &first));
    assert!(!installs(&generations, &second));
    assert!(generations.of(&asset("never filed")) > never_filed);
    assert!(queue.take_reconcile());
    let again = file_and_take(&mut queue, mesh("a"));
    assert!(installs(&generations, &again));
}

#[test]
fn a_reconcile_wanted_is_taken_once() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));

    queue.want_reconcile();
    queue.want_reconcile();

    assert!(queue.take_reconcile());
    assert!(!queue.take_reconcile());
    assert!(queue.is_out(&mesh("a")), "no decode was turned down");
}

#[test]
fn a_decode_turned_down_wants_a_reconcile_once_and_is_out_until_it_is_taken() {
    let mut queue = DecodeQueue::default();
    file_and_take(&mut queue, mesh("a"));
    file_and_take(&mut queue, mesh("b"));

    turn_down(&queue, mesh("a"));
    assert!(queue.is_out(&mesh("a")));

    assert!(queue.take_reconcile());
    assert!(!queue.is_out(&mesh("a")));
    assert!(queue.is_out(&mesh("b")), "it was not turned down");
    assert!(!queue.take_reconcile());
}

/// A decode turned down late is not the one filed since: that one stays out, alone.
#[test]
fn a_decode_turned_down_late_leaves_the_one_filed_since_out() {
    let mut queue = DecodeQueue::default();
    let first = file_and_take(&mut queue, mesh("a"));
    queue.outdate_all();
    let second = file_and_take(&mut queue, mesh("a"));
    assert!(queue.take_reconcile(), "the premise: all was outdated");
    let generations = queue.generations();

    turn_down_request(&generations, &first);
    queue.file(mesh("a"));
    assert!(queue.requests().is_empty(), "the second one is out");

    turn_down_request(&generations, &first);
    assert!(!queue.take_reconcile(), "the second one is still to come");
    assert!(queue.is_out(&mesh("a")));

    // Both turned down, whichever is noted last, it is filed again.
    queue.outdate(&asset("a"));
    turn_down_request(&generations, &second);
    turn_down_request(&generations, &first);
    file_and_take(&mut queue, mesh("a"));
}

/// Whichever counter its lease reads, a decode filed before a channel is joined is not installed.
#[test]
fn a_decode_filed_before_joining_a_channel_is_installed_on_no_counter() {
    let mut queue = DecodeQueue::default();
    for _ in 0..5 {
        queue.outdate(&asset("elsewhere"));
    }
    let former = queue.generations();
    let before = file_and_take(&mut queue, mesh("a"));
    let generations = Arc::new(Generations::default());

    queue.join(
        Channel::bounded(4, WhenFull::Reject),
        Arc::clone(&generations),
    );

    assert!(!installs(&former, &before));
    assert!(
        !installs(&generations, &before),
        "its stamp is above what the joined counter had reached"
    );
}

/// Whichever counter its lease reads, neither queue's decodes are installed after an adoption.
#[test]
fn a_decode_filed_before_an_adoption_is_installed_on_no_counter() {
    for (incoming_ahead, outgoing_ahead) in [(5, 0), (0, 5)] {
        let mut incoming = DecodeQueue::default();
        let mut outgoing = DecodeQueue::default();
        for (queue, ahead) in [(&incoming, incoming_ahead), (&outgoing, outgoing_ahead)] {
            for _ in 0..ahead {
                queue.outdate(&asset("elsewhere"));
            }
        }
        let filed = [
            file_and_take(&mut incoming, mesh("a")),
            file_and_take(&mut outgoing, mesh("a")),
        ];

        incoming.adopt(&mut outgoing);

        for request in &filed {
            assert!(!installs(&incoming.generations(), request));
            assert!(!installs(&outgoing.generations(), request));
        }
    }
}

#[test]
fn joining_a_channel_files_on_it_with_its_counter() {
    let mut queue = DecodeQueue::default();
    let former = queue.requests();
    queue.file(mesh("a"));
    let requests = Channel::bounded(4, WhenFull::Reject);
    let generations = Arc::new(Generations::default());
    generations.bump(&asset("elsewhere"));
    let stamped_before = DecodeRequest {
        uuid: asset("a"),
        type_id: TypeId::of::<Mesh>(),
        generation: generations.now(),
    };

    queue.join(requests.clone(), Arc::clone(&generations));

    assert!(Arc::ptr_eq(&queue.generations(), &generations));
    assert!(!queue.is_out(&mesh("a")));
    assert!(queue.take_reconcile());
    assert!(
        !installs(&generations, &stamped_before),
        "what was filed on that counter before is outdated"
    );
    queue.file(mesh("a"));
    let filed = requests.drain();
    assert_eq!(filed.len(), 1, "{filed:?}");
    assert_eq!(filed[0].uuid, asset("a"));
    assert_eq!(filed[0].generation, generations.now());
    assert!(installs(&generations, &filed[0]));
    assert_eq!(
        former.len(),
        1,
        "the former channel holds the first request only"
    );
}

#[test]
fn adopting_files_on_the_outgoing_queue_s_channel_with_its_counter() {
    let mut incoming = DecodeQueue::default();
    let mut outgoing = DecodeQueue::default();
    // The two counters stand apart, so a stamp tells which one it is of.
    outgoing.outdate(&asset("elsewhere"));
    outgoing.outdate(&asset("elsewhere"));
    let (engine, counter) = (outgoing.requests(), outgoing.generations());
    let before = file_and_take(&mut outgoing, mesh("a"));
    file_and_take(&mut incoming, mesh("a"));

    incoming.adopt(&mut outgoing);

    assert!(Arc::ptr_eq(&incoming.generations(), &counter));
    assert!(!incoming.is_out(&mesh("a")));
    assert!(
        !installs(&counter, &before),
        "it read the outgoing service's files"
    );
    assert!(incoming.take_reconcile());
    incoming.file(mesh("a"));
    let filed = engine.drain();
    assert_eq!(filed.len(), 1, "{filed:?}");
    assert_eq!(filed[0].uuid, asset("a"));
    assert_eq!(filed[0].generation, counter.now());
    assert!(installs(&counter, &filed[0]));
}

#[test]
fn the_outgoing_queue_is_left_the_adopting_one_s_channel_and_counter() {
    let mut incoming = DecodeQueue::default();
    let mut outgoing = DecodeQueue::default();
    let (left, counter) = (incoming.requests(), incoming.generations());
    file_and_take(&mut outgoing, mesh("a"));

    incoming.adopt(&mut outgoing);

    assert!(Arc::ptr_eq(&outgoing.generations(), &counter));
    assert!(!outgoing.is_out(&mesh("a")));
    outgoing.file(mesh("a"));
    assert_eq!(filed_on(&left), [mesh("a")]);
    assert!(incoming.requests().is_empty());
}

#[test]
fn adopting_leaves_whether_the_outgoing_queue_wants_a_reconcile() {
    for wanted in [false, true] {
        let mut incoming = DecodeQueue::default();
        let mut outgoing = DecodeQueue::default();
        if wanted {
            outgoing.want_reconcile();
        }

        incoming.adopt(&mut outgoing);

        assert_eq!(outgoing.take_reconcile(), wanted);
        assert!(incoming.take_reconcile());
    }
}
