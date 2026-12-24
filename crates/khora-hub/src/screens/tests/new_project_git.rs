// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! **Each source control box of the form changes its own option**, and the
//! options asked for are the ones the project is made with.
//!
//! No test reaches the network: no GitHub session is open.

use khora_tool_ui::testing::RecordingUiBuilder;

use crate::app::HubApp;
use crate::screens::show_new_project;
use crate::services::github::CreatedRepo;
use crate::services::project::GitInit;
use crate::state::AuthState;
use crate::tests::{ScratchFolder, hub, publish};

/// Returns the form's boxes as `[init, remote, private, push]`.
fn boxes(app: &HubApp) -> [bool; 4] {
    let git = &app.new_project.git;
    [git.init, git.remote, git.private, git.push]
}

/// Paints the New Project screen once over a 1100 x 720 window, clicking on `click`.
fn paint(app: &mut HubApp, click: &str) -> RecordingUiBuilder {
    let mut ui = RecordingUiBuilder::new(1100.0, 720.0).with_click(click);
    show_new_project(app, &mut ui);
    ui
}

/// Stands for GitHub where it must not be asked for a repository.
fn no_repository(_: &str, name: &str, _: bool) -> anyhow::Result<CreatedRepo> {
    panic!("GitHub is asked for the repository {name}");
}

/// Returns a hub signed in to GitHub, about to create `ember` with a GitHub repository.
fn signed_in(folder: &ScratchFolder) -> HubApp {
    let mut app = hub(folder);
    app.settings.auth = AuthState::Connected {
        token: "test-token".to_owned(),
        login: "tester".to_owned(),
    };
    app.new_project.name = "ember".to_owned();
    app.new_project.git.remote = true;
    app
}

/// **Each box flips its own option, and no other.**
#[test]
fn each_source_control_box_flips_its_own_option() {
    for (place, id) in ["np-git", "np-git-remote", "np-private", "np-push"]
        .into_iter()
        .enumerate()
    {
        let folder = ScratchFolder::new("git-boxes");
        let mut app = hub(&folder);
        publish(&mut app, &["v0.4.0"]);
        app.new_project.git.remote = true;
        let mut expected = boxes(&app);
        expected[place] = !expected[place];

        paint(&mut app, id);

        assert_eq!(boxes(&app), expected, "{id}");
    }
}

/// **No repository is made when none is asked for**, even with a GitHub one
/// still ticked under it; a local one is made when no GitHub one is asked for.
#[test]
fn the_repository_made_is_the_one_asked_for() {
    let folder = ScratchFolder::new("git-asked");
    let mut app = hub(&folder);
    assert!(matches!(app.build_git_init(no_repository), GitInit::Local));

    app.new_project.git.init = false;
    app.new_project.git.remote = true;
    assert!(matches!(app.build_git_init(no_repository), GitInit::None));

    assert!(app.banner.is_none(), "nothing went wrong");
}

/// **A GitHub repository asked for without a session falls back to a local
/// one**, and a banner says so.
#[test]
fn a_github_repository_without_a_session_falls_back_to_a_local_one() {
    let folder = ScratchFolder::new("git-offline");
    let mut app = hub(&folder);
    app.new_project.git.remote = true;

    assert!(matches!(app.build_git_init(no_repository), GitInit::Local));

    let banner = app.banner.as_ref().expect("a banner says so");
    assert!(banner.is_error, "{}", banner.message);
}

/// **A project refused leaves no repository on GitHub**: its folder is taken,
/// and GitHub is asked for nothing.
#[test]
fn a_project_refused_asks_github_for_no_repository() {
    let folder = ScratchFolder::new("git-refused");
    let mut app = signed_in(&folder);
    std::fs::create_dir(folder.path().join("ember")).expect("the folder taken");
    let mut asked = false;

    let written = app.write_new_project("v0.3.0", |_, _, _| {
        asked = true;
        anyhow::bail!("refused")
    });

    assert!(written.is_err(), "the project is refused");
    assert!(!asked, "GitHub is asked for nothing");
}

/// **A project's repository is asked for once its files are written**, under
/// the project's name; GitHub refusing it leaves the project, and says so.
#[test]
fn a_project_written_asks_github_for_its_repository() {
    let folder = ScratchFolder::new("git-written");
    let mut app = signed_in(&folder);
    let manifest = folder.path().join("ember").join("project.json");
    let mut asked = None;

    let written = app.write_new_project("v0.3.0", |token, name, private| {
        asked = Some((
            token.to_owned(),
            name.to_owned(),
            private,
            manifest.is_file(),
        ));
        anyhow::bail!("the name is taken")
    });

    assert_eq!(
        asked,
        Some(("test-token".to_owned(), "ember".to_owned(), true, true))
    );
    assert_eq!(
        written.expect("the project is written"),
        folder.path().join("ember")
    );
    let banner = app.banner.as_ref().expect("a banner says so");
    assert!(banner.is_error, "{}", banner.message);
    assert!(
        banner.message.contains("the name is taken"),
        "{}",
        banner.message
    );
}

/// **The rail announces the repository that will be made**: a GitHub one only
/// when it is ticked and a session is open to make it.
#[test]
fn the_rail_announces_the_repository_that_will_be_made() {
    let folder = ScratchFolder::new("git-rail");
    let mut app = signed_in(&folder);
    publish(&mut app, &["v0.4.0"]);
    let rail = |app: &mut HubApp| {
        let ui = paint(app, "nothing");
        ["+ GitHub remote", "local repository", "skipped"].map(|line| ui.painted_text(line))
    };

    assert_eq!(rail(&mut app), [true, false, false], "ticked, signed in");

    app.new_project.git.remote = false;
    assert_eq!(rail(&mut app), [false, true, false], "not ticked");

    app.new_project.git.remote = true;
    app.settings.auth = AuthState::Disconnected;
    assert_eq!(rail(&mut app), [false, true, false], "ticked, signed out");

    app.new_project.git.init = false;
    assert_eq!(rail(&mut app), [false, false, true], "no repository");
}
