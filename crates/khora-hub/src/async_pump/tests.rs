// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **The pump asks for frames only while something runs, and says how a
//! download ended.**
//!
//! No test completes a download here: that saves the hub's config in the
//! user's home folder. The outcome given is always a failure.

use std::sync::mpsc::channel;

use super::pump_async_messages;
use crate::app::HubApp;
use crate::services::download::DownloadMessage;
use crate::state::StatusLine;
use crate::tests::{RecordingContext, ScratchFolder, download, hub, release};

/// Pumps `app` once, and returns how many frames it asked for.
fn pump(app: &mut HubApp) -> usize {
    let mut ctx = RecordingContext::default();
    pump_async_messages(app, &mut ctx);
    ctx.repaints
}

/// Returns the message of the error banner `app` shows.
fn error_banner(app: &HubApp) -> &str {
    let banner = app.banner.as_ref().expect("a banner is shown");
    assert!(banner.is_error, "news, not an error: {}", banner.message);
    &banner.message
}

/// **A hub that waits for nothing asks for no frame.**
#[test]
fn a_hub_that_waits_for_nothing_asks_for_no_frame() {
    let folder = ScratchFolder::new("pump-idle");

    assert_eq!(pump(&mut hub(&folder)), 0);
}

/// **A frame is asked for while releases are fetched**, so that the answer
/// shows without an input; not once it came.
#[test]
fn a_frame_is_asked_for_while_releases_are_fetched() {
    let folder = ScratchFolder::new("pump-fetch");
    let mut app = hub(&folder);
    let (sender, answer) = channel();
    app.releases.listen(answer);

    assert!(pump(&mut app) > 0, "the answer is waited for");
    assert!(pump(&mut app) > 0, "and still is");

    sender
        .send(Ok(vec![release("v0.4.0")]))
        .expect("the hub listens");
    assert_eq!(pump(&mut app), 0, "the answer came");
    let tags: Vec<&str> = app
        .releases
        .releases()
        .iter()
        .map(|release| release.tag_name.as_str())
        .collect();
    assert_eq!(tags, ["v0.4.0"], "and is taken");
    assert_eq!(pump(&mut app), 0, "nothing is waited for");
}

/// **A request that dies without an answer is not waited for for ever.**
#[test]
fn a_request_that_dies_without_an_answer_asks_for_no_more_frames() {
    let folder = ScratchFolder::new("pump-fetch-gone");
    let mut app = hub(&folder);
    let (sender, answer) = channel();
    app.releases.listen(answer);
    drop(sender);

    pump(&mut app);

    assert_eq!(pump(&mut app), 0, "nothing is waited for");
    assert!(app.releases.error().is_some(), "it is said");
}

/// **A frame is asked for while an engine downloads**, not once it ended.
#[test]
fn a_frame_is_asked_for_while_an_engine_downloads() {
    let folder = ScratchFolder::new("pump-download");
    let mut app = hub(&folder);
    let sender = download(&mut app, "v0.4.0");

    assert!(pump(&mut app) > 0, "it runs");
    sender
        .send(DownloadMessage::Progress(40, 100))
        .expect("the hub listens");
    assert!(pump(&mut app) > 0, "it still runs");
    let ratio = app.engine_download.as_ref().expect("it runs").ratio();
    assert!(
        (ratio - 0.4).abs() < 1e-6,
        "its progress is applied: {ratio}"
    );

    sender
        .send(DownloadMessage::Error("the disk is full".to_owned()))
        .expect("the hub listens");
    assert_eq!(pump(&mut app), 0, "it ended");
    assert_eq!(pump(&mut app), 0, "nothing runs");
}

/// **A failed download leaves room for another and says why in the banner.**
#[test]
fn a_failed_download_leaves_room_for_another_and_says_why() {
    let folder = ScratchFolder::new("pump-failed");
    let mut app = hub(&folder);
    let sender = download(&mut app, "v0.4.0");
    sender
        .send(DownloadMessage::Progress(40, 100))
        .expect("the hub listens");
    sender
        .send(DownloadMessage::Error("the disk is full".to_owned()))
        .expect("the hub listens");

    pump(&mut app);

    assert!(app.engine_download.is_none(), "nothing downloads");
    assert_eq!(
        error_banner(&app),
        "Engine download failed: the disk is full"
    );
    let installed: Vec<&str> = app
        .config
        .engines
        .iter()
        .map(|engine| engine.version.as_str())
        .collect();
    assert_eq!(installed, ["v0.3.0"], "no engine is added");
}

/// **A download that dies without an outcome is a failed one.**
#[test]
fn a_download_that_dies_without_an_outcome_is_a_failed_one() {
    let folder = ScratchFolder::new("pump-gone");
    let mut app = hub(&folder);
    drop(download(&mut app, "v0.4.0"));

    pump(&mut app);

    assert!(app.engine_download.is_none(), "nothing downloads");
    let message = error_banner(&app);
    assert!(message.starts_with("Engine download failed: "), "{message}");
}

/// **A failed download ends the creation that waited for it**, and the form says so.
#[test]
fn a_failed_download_ends_the_creation_that_waited_for_it() {
    let folder = ScratchFolder::new("pump-creation");
    let mut app = hub(&folder);
    app.new_project.name = "ember".to_owned();
    app.new_project.creating_after_download = true;
    app.new_project.status = Some(StatusLine::while_downloading("Downloading engine\u{2026}"));
    let sender = download(&mut app, "v0.4.0");
    sender
        .send(DownloadMessage::Error("the disk is full".to_owned()))
        .expect("the hub listens");

    pump(&mut app);

    assert!(!app.new_project.creating_after_download, "it waits no more");
    let status = app.new_project.status.as_ref().expect("the form says so");
    assert!(status.text.contains("the disk is full"), "{}", status.text);
    assert!(!status.success);
    assert!(error_banner(&app).contains("the disk is full"));
    assert!(
        !folder.path().join("ember").exists(),
        "no project is created"
    );
}

/// **A failed download no creation waited for leaves the form alone.**
#[test]
fn a_failed_download_no_creation_waited_for_leaves_the_form_alone() {
    let folder = ScratchFolder::new("pump-form");
    let mut app = hub(&folder);
    app.new_project.name = "ember".to_owned();
    app.new_project.status = Some(StatusLine::problem("Pick an engine."));
    let sender = download(&mut app, "v0.4.0");
    sender
        .send(DownloadMessage::Error("the disk is full".to_owned()))
        .expect("the hub listens");

    pump(&mut app);

    assert!(app.engine_download.is_none(), "the premise: it ended");
    let status = app.new_project.status.as_ref().expect("the form's status");
    assert_eq!(status.text, "Pick an engine.");
    assert_eq!(app.new_project.name, "ember");
}
