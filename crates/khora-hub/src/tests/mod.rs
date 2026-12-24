// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! What the hub's tests share: a hub in memory, releases, and a download fed by hand.
//!
//! Nothing here reaches the network, the user's home folder or a process: an
//! asset's address is no URL, so a download started by mistake fails before it
//! sends anything.

mod recording_context;
mod scratch_folder;

use std::sync::mpsc::{Sender, channel};

use khora_sdk::trust::TrustStore;

pub(crate) use recording_context::RecordingContext;
pub(crate) use scratch_folder::ScratchFolder;

use crate::app::HubApp;
use crate::services::config::{EngineInstall, HubConfig};
use crate::services::download::DownloadMessage;
use crate::services::github::{GithubAsset, GithubRelease};
use crate::state::{
    EngineDownload, EngineManagerState, HomeState, NewProjectState, ReleaseFetch, Screen,
    SettingsState,
};

/// Returns the name of the `kind` archive (`engine`, `runtime`) for this machine.
fn archive_here(kind: &str) -> String {
    if cfg!(windows) {
        format!("khora-{kind}-windows-x86_64.zip")
    } else if cfg!(target_os = "macos") {
        format!("khora-{kind}-macos-aarch64.tar.gz")
    } else {
        format!("khora-{kind}-linux-x86_64.tar.gz")
    }
}

/// Returns a file of `size` bytes named `name`, whose address is no URL.
pub(crate) fn asset(name: &str, size: u64) -> GithubAsset {
    GithubAsset {
        name: name.to_owned(),
        browser_download_url: format!("no-url/{name}"),
        size,
    }
}

/// Returns the release `tag`: an editor of 3 MB and a runtime of 1 MB, for this machine.
pub(crate) fn release(tag: &str) -> GithubRelease {
    GithubRelease {
        tag_name: tag.to_owned(),
        prerelease: false,
        assets: vec![
            asset(&archive_here("engine"), 3_000_000),
            asset(&archive_here("runtime"), 1_000_000),
        ],
    }
}

/// Returns engine `version` as installed, its editor binary missing.
pub(crate) fn install(version: &str) -> EngineInstall {
    EngineInstall {
        version: version.to_owned(),
        editor_binary: format!("no-editor-here/{version}"),
        runtime_binary: None,
        source: "github".to_owned(),
    }
}

/// Returns a hub in memory whose new project goes in `folder`, engine `v0.3.0` installed.
pub(crate) fn hub(folder: &ScratchFolder) -> HubApp {
    let mut app = HubApp {
        config: HubConfig {
            recent_projects: Vec::new(),
            engines: vec![install("v0.3.0")],
            local_engine_repo: None,
        },
        screen: Screen::Home,
        banner: None,
        home: HomeState::default(),
        new_project: NewProjectState::new(),
        releases: ReleaseFetch::default(),
        engine_download: None,
        engine_manager: EngineManagerState::default(),
        settings: SettingsState::default(),
        splash: None,
        trust_store: TrustStore::new(Some(folder.path().join("trust.ron"))),
        trust_prompt: None,
    };
    app.new_project.path = folder.path().to_string_lossy().into_owned();
    app
}

/// Gives `app` the releases `tags`, as a request that answered.
pub(crate) fn publish(app: &mut HubApp, tags: &[&str]) {
    let (answer, answers) = channel();
    app.releases.listen(answers);
    answer
        .send(Ok(tags.iter().map(|tag| release(tag)).collect()))
        .expect("the hub listens");
    assert!(!app.releases.poll(), "the premise: the request ended");
}

/// Makes engine `version`, 100 bytes long, download in `app`, and returns what feeds it.
pub(crate) fn download(app: &mut HubApp, version: &str) -> Sender<DownloadMessage> {
    let (sender, messages) = channel();
    app.engine_download = Some(EngineDownload::listen(version, 100, messages));
    sender
}

/// Asserts that `app` still downloads `version`, fed by `sender`, with no outcome yet.
///
/// Sends 30 of its 100 bytes: a download put in its place would not hear them.
pub(crate) fn assert_still_downloads(
    app: &mut HubApp,
    version: &str,
    sender: &Sender<DownloadMessage>,
) {
    let running = app.engine_download.as_mut().expect("a download runs");
    assert_eq!(running.version(), version);
    sender
        .send(DownloadMessage::Progress(30, 100))
        .expect("the first download is still listened to");
    assert!(running.poll().is_none(), "it has not ended");
    assert!((running.ratio() - 0.3).abs() < 1e-6, "{}", running.ratio());
}
