// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **A download tells how far it is, then how it ended**, and always ends: by
//! its outcome, or by its sender going.
//!
//! No test reaches the network: every download is a channel fed by hand.

use std::sync::mpsc::{Sender, channel};

use crate::services::download::DownloadMessage;
use crate::state::EngineDownload;
use crate::tests::install;

/// Returns the download of `v0.4.0`, `total` bytes long, and what feeds it.
fn download(total: u64) -> (Sender<DownloadMessage>, EngineDownload) {
    let (sender, messages) = channel();
    (sender, EngineDownload::listen("v0.4.0", total, messages))
}

/// Queues `messages` on `sender`.
fn queue(sender: &Sender<DownloadMessage>, messages: impl IntoIterator<Item = DownloadMessage>) {
    for message in messages {
        sender.send(message).expect("the download listens");
    }
}

/// Asserts that `download` is `expected` of the way.
fn assert_ratio(download: &EngineDownload, expected: f32) {
    let ratio = download.ratio();
    assert!((ratio - expected).abs() < 1e-6, "{ratio}, not {expected}");
}

/// **A download names its version and starts at nothing.**
#[test]
fn a_download_names_its_version_and_starts_at_nothing() {
    let (_sender, mut download) = download(100);

    assert_eq!(download.version(), "v0.4.0");
    assert_ratio(&download, 0.0);
    assert!(download.poll().is_none(), "nothing was said");
    assert_ratio(&download, 0.0);
}

/// **The progress queued is applied, and the last one wins**, its total too.
#[test]
fn the_last_progress_queued_wins() {
    let (sender, mut download) = download(100);

    queue(
        &sender,
        [
            DownloadMessage::Progress(10, 100),
            DownloadMessage::Progress(40, 100),
        ],
    );
    assert!(download.poll().is_none(), "it has not ended");
    assert_ratio(&download, 0.4);

    queue(&sender, [DownloadMessage::Progress(50, 200)]);
    assert!(download.poll().is_none(), "it has not ended");
    assert_ratio(&download, 0.25);
}

/// **The part downloaded lies between 0 and 1**, 0 when the total is unknown.
#[test]
fn the_part_downloaded_lies_between_0_and_1() {
    let (sender, mut unknown) = download(0);
    assert_ratio(&unknown, 0.0);
    queue(&sender, [DownloadMessage::Progress(10, 0)]);
    assert!(unknown.poll().is_none());
    assert_ratio(&unknown, 0.0);

    let (sender, mut over) = download(100);
    queue(&sender, [DownloadMessage::Progress(150, 100)]);
    assert!(over.poll().is_none());
    assert_ratio(&over, 1.0);
}

/// **A completed download gives its install**, past the progress queued before
/// it, though its sender is gone.
#[test]
fn a_completed_download_gives_its_install() {
    let (sender, mut download) = download(100);
    queue(
        &sender,
        [
            DownloadMessage::Progress(40, 100),
            DownloadMessage::Progress(100, 100),
            DownloadMessage::Completed(install("v0.4.0")),
        ],
    );
    drop(sender);

    let installed = download.poll().expect("it ended").expect("it did not fail");

    assert_eq!(installed.version, "v0.4.0");
    assert_eq!(installed.editor_binary, install("v0.4.0").editor_binary);
}

/// **A failed download gives its message**, past the progress queued before it.
#[test]
fn a_failed_download_gives_its_message() {
    let (sender, mut download) = download(100);
    queue(
        &sender,
        [
            DownloadMessage::Progress(40, 100),
            DownloadMessage::Error("the disk is full".to_owned()),
        ],
    );
    drop(sender);

    let error = download.poll().expect("it ended").expect_err("it failed");

    assert_eq!(error, "the disk is full");
}

/// **A download whose sender is gone without an outcome fails**, whether or
/// not progress was queued.
#[test]
fn a_download_whose_sender_is_gone_fails() {
    for progress in [None, Some(DownloadMessage::Progress(40, 100))] {
        let (sender, mut download) = download(100);
        queue(&sender, progress);
        drop(sender);

        let error = download.poll().expect("it ended").expect_err("it failed");

        assert!(!error.is_empty(), "it says so");
    }
}
