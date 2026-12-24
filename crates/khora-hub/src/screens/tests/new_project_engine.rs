// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **The engine the form creates with is the one the user chose**, whatever
//! the list of engines becomes, and the form never says an engine downloads
//! when none does.
//!
//! No test reaches the network, the home folder or a process: the project's
//! folder is taken, so no creation can succeed, and every download is fed by
//! hand and never completes.

use khora_tool_ui::testing::RecordingUiBuilder;

use crate::app::HubApp;
use crate::async_pump::pump_async_messages;
use crate::screens::show_new_project;
use crate::services::download::DownloadMessage;
use crate::tests::{RecordingContext, ScratchFolder, download, hub, install, publish};

/// Paints the New Project screen once over a 1100 x 720 window, clicking on `click`.
fn paint(app: &mut HubApp, click: &str) {
    let mut ui = RecordingUiBuilder::new(1100.0, 720.0).with_click(click);
    show_new_project(app, &mut ui);
}

/// Returns a hub about to create `ember` in `folder`, where that folder is taken.
///
/// Engine `v0.3.0` is installed, `v0.5.0` and `v0.4.0` are published: the
/// form lists them in that order.
fn creating(folder: &ScratchFolder) -> HubApp {
    std::fs::create_dir(folder.path().join("ember")).expect("the project's folder");
    let mut app = hub(folder);
    publish(&mut app, &["v0.5.0", "v0.4.0"]);
    app.new_project.name = "ember".to_owned();
    app
}

/// Returns what the form of `app` says.
fn said(app: &HubApp) -> &str {
    app.new_project
        .status
        .as_ref()
        .map_or("", |status| status.text.as_str())
}

/// **The engine chosen stays chosen when the releases are fetched again**: a
/// version published since does not take its place.
#[test]
fn the_engine_chosen_stays_chosen_when_a_new_version_is_published() {
    let folder = ScratchFolder::new("chosen-refresh");
    let mut app = creating(&folder);
    paint(&mut app, "np-engine-2");

    publish(&mut app, &["v0.6.0", "v0.5.0", "v0.4.0"]);
    let _sender = download(&mut app, "v0.4.0");
    paint(&mut app, "np-create");

    assert!(
        app.new_project.creating_after_download,
        "v0.4.0 was chosen, and downloads: the creation waits for it: {}",
        said(&app)
    );
}

/// **The engine chosen stays chosen once the engine downloading before it is
/// installed**: Create, clicked again as the form asked, creates with it.
#[test]
fn the_engine_chosen_stays_chosen_once_the_one_in_the_way_is_installed() {
    let folder = ScratchFolder::new("chosen-install");
    let mut app = creating(&folder);
    let _first = download(&mut app, "v0.4.0");
    paint(&mut app, "np-engine-1");
    paint(&mut app, "np-create");
    assert!(
        said(&app).contains("v0.4.0"),
        "the premise: it is in the way: {}",
        said(&app)
    );

    app.config.engines.push(install("v0.4.0"));
    let _second = download(&mut app, "v0.5.0");
    paint(&mut app, "np-create");

    assert!(
        app.new_project.creating_after_download,
        "v0.5.0 was chosen, and downloads: the creation waits for it: {}",
        said(&app)
    );
}

/// **The form stops saying an engine downloads once that download ended.**
#[test]
fn the_form_stops_saying_an_engine_downloads_once_it_ended() {
    let folder = ScratchFolder::new("status-ended");
    let mut app = creating(&folder);
    let sender = download(&mut app, "v0.4.0");
    paint(&mut app, "np-engine-1");
    paint(&mut app, "np-create");
    assert!(
        said(&app).contains("still downloading"),
        "the premise: it says so: {}",
        said(&app)
    );

    sender
        .send(DownloadMessage::Error("the disk is full".to_owned()))
        .expect("the hub listens");
    pump_async_messages(&mut app, &mut RecordingContext::default());

    assert!(app.engine_download.is_none(), "the premise: it ended");
    assert!(
        !said(&app).contains("still downloading"),
        "nothing downloads: {}",
        said(&app)
    );
}
