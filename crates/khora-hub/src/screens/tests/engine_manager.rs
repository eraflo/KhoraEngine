// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **The Engine Manager offers one download at a time**, whichever screen
//! started it.
//!
//! No test reaches the network: the releases are given, the download is fed by
//! hand, and an asset's address is no URL.

use khora_tool_ui::testing::RecordingUiBuilder;

use crate::app::HubApp;
use crate::screens::show_engine_manager;
use crate::services::download::DownloadMessage;
use crate::tests::{ScratchFolder, assert_still_downloads, download, hub, publish};

/// Paints the Engine Manager once over a 1100 x 720 window, clicking on `click`.
fn paint(app: &mut HubApp, click: &str) -> RecordingUiBuilder {
    let mut ui = RecordingUiBuilder::new(1100.0, 720.0).with_click(click);
    show_engine_manager(app, &mut ui);
    ui
}

/// **A click on Download while an engine downloads changes nothing**, on
/// another version or on the same one.
#[test]
fn a_click_on_download_while_an_engine_downloads_changes_nothing() {
    for clicked in ["em-dl-v0.5.0", "em-dl-v0.4.0"] {
        let folder = ScratchFolder::new("manager-click");
        let mut app = hub(&folder);
        publish(&mut app, &["v0.5.0", "v0.4.0"]);
        let sender = download(&mut app, "v0.4.0");

        let ui = paint(&mut app, clicked);

        assert!(
            ui.painted_text("v0.5.0") && ui.painted_text("v0.4.0"),
            "the premise: the releases are listed: {:?}",
            ui.texts()
        );
        assert_still_downloads(&mut app, "v0.4.0", &sender);
        assert!(app.banner.is_none(), "nothing is said");
    }
}

/// **The Engine Manager shows how far the running download is.**
#[test]
fn the_engine_manager_shows_how_far_the_running_download_is() {
    let folder = ScratchFolder::new("manager-progress");
    let mut app = hub(&folder);
    publish(&mut app, &["v0.5.0", "v0.4.0"]);
    let quiet = paint(&mut app, "");
    assert!(
        !quiet.painted_text("Downloading engine"),
        "nothing downloads: {:?}",
        quiet.texts()
    );

    let sender = download(&mut app, "v0.4.0");
    sender
        .send(DownloadMessage::Progress(40, 100))
        .expect("the hub listens");
    let running = app.engine_download.as_mut().expect("it runs");
    assert!(running.poll().is_none(), "the premise: it has not ended");
    let ui = paint(&mut app, "");

    assert!(
        ui.painted_text("Downloading engine") && ui.painted_text("40%"),
        "{:?}",
        ui.texts()
    );
}

/// **The Engine Manager offers to download each release not installed.**
#[test]
fn the_engine_manager_offers_each_release_not_installed() {
    let folder = ScratchFolder::new("manager-offers");
    let mut app = hub(&folder);
    publish(&mut app, &["v0.5.0", "v0.4.0", "v0.3.0"]);

    let ui = paint(&mut app, "");

    let offered: Vec<&str> = ui
        .interact_ids()
        .into_iter()
        .filter(|id| id.starts_with("em-dl-"))
        .collect();
    assert_eq!(offered, ["em-dl-v0.5.0", "em-dl-v0.4.0"]);
}
