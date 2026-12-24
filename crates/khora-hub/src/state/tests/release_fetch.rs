// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **The releases last fetched stay until others take their place**, and a
//! request always ends: by its answer, or by its sender going.
//!
//! No test reaches the network: every request is a channel fed by hand, and
//! `ask` and `ask_once` are called only where they have nothing to ask.

use std::sync::mpsc::{Sender, channel};

use crate::services::github::GithubRelease;
use crate::state::ReleaseFetch;
use crate::tests::release;

/// What a request answers.
type Answer = Result<Vec<GithubRelease>, String>;

/// Returns a request `fetch` waits for, to answer by hand.
fn request(fetch: &mut ReleaseFetch) -> Sender<Answer> {
    let (sender, answer) = channel();
    fetch.listen(answer);
    sender
}

/// Answers a request of `fetch` with `answer`, and takes it.
fn answered(fetch: &mut ReleaseFetch, answer: Answer) {
    request(fetch).send(answer).expect("the fetch listens");
    assert!(!fetch.poll(), "the request ended");
}

/// Returns the tags of the releases `fetch` holds.
fn tags(fetch: &ReleaseFetch) -> Vec<&str> {
    fetch
        .releases()
        .iter()
        .map(|release| release.tag_name.as_str())
        .collect()
}

/// **Nothing is asked until someone asks**: no request, no release, no error.
#[test]
fn nothing_is_asked_until_someone_asks() {
    let mut fetch = ReleaseFetch::default();

    assert!(!fetch.is_running());
    assert!(!fetch.poll(), "nothing runs");
    assert!(fetch.releases().is_empty());
    assert_eq!(fetch.error(), None);
}

/// **A request runs until its answer comes.**
#[test]
fn a_request_runs_until_its_answer_comes() {
    let mut fetch = ReleaseFetch::default();
    let sender = request(&mut fetch);

    assert!(fetch.is_running());
    assert!(fetch.poll(), "no answer came");
    assert!(fetch.is_running());

    sender
        .send(Ok(vec![release("v0.4.0")]))
        .expect("the fetch listens");
    assert!(!fetch.poll(), "the answer came");
    assert!(!fetch.is_running());
}

/// **An answer replaces the releases and ends the request.**
///
/// Polled again, the fetch keeps them: a request that answered did not fail,
/// though its sender is gone.
#[test]
fn an_answer_replaces_the_releases_and_ends_the_request() {
    let mut fetch = ReleaseFetch::default();
    answered(&mut fetch, Ok(vec![release("v0.3.0")]));
    assert_eq!(tags(&fetch), ["v0.3.0"]);

    answered(&mut fetch, Ok(vec![release("v0.5.0"), release("v0.4.0")]));

    for _ in 0..2 {
        assert_eq!(tags(&fetch), ["v0.5.0", "v0.4.0"]);
        assert!(!fetch.is_running());
        assert_eq!(fetch.error(), None);
        assert!(!fetch.poll(), "nothing runs");
    }
}

/// **A failed request keeps the former releases and says why.**
#[test]
fn a_failed_request_keeps_the_former_releases_and_says_why() {
    let mut fetch = ReleaseFetch::default();
    answered(&mut fetch, Ok(vec![release("v0.4.0")]));

    answered(&mut fetch, Err("GitHub is down".to_owned()));

    assert_eq!(fetch.error(), Some("GitHub is down"));
    assert_eq!(tags(&fetch), ["v0.4.0"]);
    assert!(!fetch.is_running());
}

/// **Asking again clears the error**, and keeps the releases until the answer.
#[test]
fn asking_again_clears_the_error() {
    let mut fetch = ReleaseFetch::default();
    answered(&mut fetch, Ok(vec![release("v0.4.0")]));
    answered(&mut fetch, Err("GitHub is down".to_owned()));

    let _sender = request(&mut fetch);

    assert_eq!(fetch.error(), None);
    assert!(fetch.is_running());
    assert_eq!(tags(&fetch), ["v0.4.0"]);
}

/// **A request whose sender is gone without an answer fails**, and ends.
#[test]
fn a_request_whose_sender_is_gone_fails() {
    let mut fetch = ReleaseFetch::default();
    answered(&mut fetch, Ok(vec![release("v0.4.0")]));

    drop(request(&mut fetch));

    assert!(!fetch.poll(), "no answer can come");
    assert!(!fetch.is_running());
    assert!(
        fetch.error().is_some_and(|error| !error.is_empty()),
        "it says so: {:?}",
        fetch.error()
    );
    assert_eq!(tags(&fetch), ["v0.4.0"], "the former releases are kept");
}

/// **Asking while a request runs asks nothing**: its answer is still taken.
#[test]
fn asking_while_a_request_runs_asks_nothing() {
    let mut fetch = ReleaseFetch::default();
    let sender = request(&mut fetch);

    fetch.ask();
    fetch.ask_once();

    sender
        .send(Ok(vec![release("v0.4.0")]))
        .expect("the first request is still listened to");
    assert!(!fetch.poll());
    assert_eq!(tags(&fetch), ["v0.4.0"]);
}

/// **`ask_once` asks nothing once the releases were asked for**, whatever the answer was.
#[test]
fn asking_once_asks_nothing_once_asked() {
    let mut fetch = ReleaseFetch::default();
    answered(&mut fetch, Err("GitHub is down".to_owned()));

    fetch.ask_once();
    assert!(!fetch.is_running(), "a failure is not asked again");
    assert_eq!(fetch.error(), Some("GitHub is down"));

    answered(&mut fetch, Ok(Vec::new()));

    fetch.ask_once();
    assert!(!fetch.is_running(), "nor is an answer with no release");
}
