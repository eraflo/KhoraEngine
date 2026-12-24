// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `ReleaseFetch`: the published engine releases and the request that brings them.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::services::github::{self, GithubRelease};

/// The published engine releases, and the request that brings them, if any.
#[derive(Default)]
pub struct ReleaseFetch {
    /// The releases last fetched, newest first.
    releases: Vec<GithubRelease>,
    /// Why the last request failed, if it did.
    error: Option<String>,
    /// Where the running request answers; `None` while none runs.
    answer: Option<Receiver<Result<Vec<GithubRelease>, String>>>,
    /// Whether a request was ever made.
    asked: bool,
}

impl ReleaseFetch {
    /// Asks GitHub for the releases, unless they were ever asked for.
    pub(crate) fn ask_once(&mut self) {
        if !self.asked {
            self.ask();
        }
    }

    /// Asks GitHub for the releases, unless a request runs.
    pub(crate) fn ask(&mut self) {
        if !self.is_running() {
            self.listen(github::fetch_engine_versions_async());
        }
    }

    /// Waits for the releases on `answer`, as the running request.
    ///
    /// The error of a former request is cleared, its releases kept.
    pub(crate) fn listen(&mut self, answer: Receiver<Result<Vec<GithubRelease>, String>>) {
        self.answer = Some(answer);
        self.asked = true;
        self.error = None;
    }

    /// Takes the answer if it came, and returns whether the request still runs.
    ///
    /// A request that failed, or whose sender is gone without an answer, sets
    /// the error and keeps the former releases.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(answer) = self.answer.as_ref() else {
            return false;
        };
        let answer = match answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => {
                Err("the request ended without an answer".to_owned())
            }
        };
        self.answer = None;
        match answer {
            Ok(releases) => self.releases = releases,
            Err(e) => {
                log::warn!("The engine releases could not be fetched: {e}");
                self.error = Some(e);
            }
        }
        false
    }

    /// Returns whether a request runs.
    pub(crate) fn is_running(&self) -> bool {
        self.answer.is_some()
    }

    /// Returns the releases last fetched, newest first.
    pub(crate) fn releases(&self) -> &[GithubRelease] {
        &self.releases
    }

    /// Returns why the last request failed, if it did.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
