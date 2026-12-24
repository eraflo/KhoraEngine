// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `EngineDownload`: an engine being downloaded and installed.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::services::config::EngineInstall;
use crate::services::download::{self, DownloadMessage};
use crate::services::github::GithubAsset;

/// An engine being downloaded and installed.
pub struct EngineDownload {
    /// The release's tag.
    version: String,
    /// The bytes received.
    done: u64,
    /// The bytes to receive, 0 when unknown.
    total: u64,
    /// Where the download says its progress and its outcome.
    messages: Receiver<DownloadMessage>,
}

impl EngineDownload {
    /// Starts downloading engine `version` in the background, its runtime too when given.
    pub(crate) fn start(
        version: &str,
        editor: &GithubAsset,
        runtime: Option<&GithubAsset>,
    ) -> Self {
        let total = editor.size + runtime.map_or(0, |asset| asset.size);
        Self::listen(
            version,
            total,
            download::start_download(editor, runtime, version),
        )
    }

    /// Returns the download of engine `version`, `total` bytes long, whose messages come on `messages`.
    pub(crate) fn listen(version: &str, total: u64, messages: Receiver<DownloadMessage>) -> Self {
        Self {
            version: version.to_owned(),
            done: 0,
            total,
            messages,
        }
    }

    /// Applies the progress queued, and returns the outcome once the download ended.
    ///
    /// Drop the download once an outcome is returned.
    ///
    /// # Errors
    ///
    /// The outcome is an error when the download failed, or when its sender is
    /// gone without an outcome.
    pub(crate) fn poll(&mut self) -> Option<Result<EngineInstall, String>> {
        loop {
            match self.messages.try_recv() {
                Ok(DownloadMessage::Progress(done, total)) => {
                    self.done = done;
                    self.total = total;
                }
                Ok(DownloadMessage::Completed(install)) => return Some(Ok(install)),
                Ok(DownloadMessage::Error(e)) => return Some(Err(e)),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(Err("the download ended without an outcome".to_owned()));
                }
            }
        }
    }

    /// Returns the release's tag.
    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    /// Returns the part downloaded, from 0 to 1; 0 when the total is unknown.
    pub(crate) fn ratio(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f32 / self.total as f32).min(1.0)
    }
}
