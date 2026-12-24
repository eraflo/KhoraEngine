// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **Create waits for the engine it needs, and never starts a second
//! download.**
//!
//! No test reaches the network, the home folder or a process: the download is
//! fed by hand and never completes, and an asset's address is no URL.

use khora_tool_ui::testing::RecordingUiBuilder;

use crate::app::HubApp;
use crate::screens::show_new_project;
use crate::state::EngineChoice;
use crate::tests::{ScratchFolder, assert_still_downloads, download, hub, publish};

/// Paints the New Project screen once over a 1100 x 720 window, clicking on `click`.
fn paint(app: &mut HubApp, click: &str) -> RecordingUiBuilder {
    let mut ui = RecordingUiBuilder::new(1100.0, 720.0).with_click(click);
    show_new_project(app, &mut ui);
    ui
}

/// Returns a hub about to create `ember` in `folder` with engine `version`.
///
/// Engine `v0.3.0` is installed, `v0.5.0` and `v0.4.0` are published.
fn creating_with(folder: &ScratchFolder, version: &str) -> HubApp {
    let mut app = hub(folder);
    publish(&mut app, &["v0.5.0", "v0.4.0"]);
    app.new_project.name = "ember".to_owned();
    assert!(
        app.engine_choices()
            .iter()
            .any(|choice| choice.version() == version),
        "the engine is offered"
    );
    app.new_project.engine = Some(version.to_owned());
    app
}

/// **Create on the version being downloaded waits for it**: no second download
/// starts, and nothing is created yet.
#[test]
fn create_on_the_version_being_downloaded_waits_for_it() {
    let folder = ScratchFolder::new("create-same");
    let mut app = creating_with(&folder, "v0.4.0");
    let sender = download(&mut app, "v0.4.0");

    paint(&mut app, "np-create");

    assert!(app.new_project.creating_after_download, "it waits");
    assert_still_downloads(&mut app, "v0.4.0", &sender);
    assert!(!folder.path().join("ember").exists(), "nothing is created");
}

/// **Create on another version than the one being downloaded starts nothing
/// and waits for nothing**, and the form names the version in the way.
#[test]
fn create_on_another_version_than_the_one_downloading_says_why_it_does_nothing() {
    let folder = ScratchFolder::new("create-other");
    let mut app = creating_with(&folder, "v0.5.0");
    let sender = download(&mut app, "v0.4.0");

    paint(&mut app, "np-create");

    assert!(!app.new_project.creating_after_download, "it does not wait");
    assert_still_downloads(&mut app, "v0.4.0", &sender);
    let status = app.new_project.status.as_ref().expect("the form says why");
    assert!(!status.success);
    assert!(
        status.text.contains("v0.4.0"),
        "it names the version downloading: {}",
        status.text
    );
    assert!(!folder.path().join("ember").exists(), "nothing is created");
}

/// **Create on an installed engine does not wait for a download**: here it
/// fails at once, its folder being taken, and the download goes on.
#[test]
fn create_on_an_installed_engine_does_not_wait_for_a_download() {
    let folder = ScratchFolder::new("create-installed");
    let mut app = creating_with(&folder, "v0.3.0");
    let sender = download(&mut app, "v0.4.0");
    std::fs::create_dir(folder.path().join("ember")).expect("the project's folder");

    paint(&mut app, "np-create");

    assert!(!app.new_project.creating_after_download, "it does not wait");
    let status = app.new_project.status.as_ref().expect("the form says why");
    assert!(status.text.contains("already exists"), "{}", status.text);
    assert_still_downloads(&mut app, "v0.4.0", &sender);
}

/// **The engine choices are the installed ones, then the releases not
/// installed**, each with its editor and its runtime to download.
#[test]
fn the_engine_choices_are_the_installed_ones_then_the_releases_not_installed() {
    let folder = ScratchFolder::new("choices");
    let mut app = hub(&folder);
    publish(&mut app, &["v0.5.0", "v0.4.0", "v0.3.0"]);

    let choices = app.engine_choices();

    let versions: Vec<&str> = choices.iter().map(EngineChoice::version).collect();
    assert_eq!(versions, ["v0.3.0", "v0.5.0", "v0.4.0"]);
    assert!(matches!(choices[0], EngineChoice::Installed(_)));
    for choice in &choices[1..] {
        let EngineChoice::Remote {
            editor, runtime, ..
        } = choice
        else {
            panic!("{} is not installed", choice.version());
        };
        assert!(editor.name.starts_with("khora-engine-"), "{}", editor.name);
        assert_eq!(editor.size, 3_000_000);
        let runtime = runtime.as_ref().expect("the release carries a runtime");
        assert!(
            runtime.name.starts_with("khora-runtime-"),
            "{}",
            runtime.name
        );
        assert_eq!(runtime.size, 1_000_000);
    }

    let ui = paint(&mut app, "");
    let cards: Vec<&str> = ui
        .interact_ids()
        .into_iter()
        .filter(|id| id.starts_with("np-engine-"))
        .collect();
    assert_eq!(cards, ["np-engine-0", "np-engine-1", "np-engine-2"]);
}
