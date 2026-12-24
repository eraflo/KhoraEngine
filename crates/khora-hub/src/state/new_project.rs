// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! New Project form state. The `EngineChoice` that drives the engine combo
//! lives beside it.

use super::{GitOptions, StatusLine};

pub use super::engine_choice::EngineChoice;

/// New Project form state.
pub struct NewProjectState {
    /// The project's name.
    pub name: String,
    /// The folder the project's folder is made in.
    pub path: String,
    /// The version of the engine chosen; the first one offered while `None`.
    ///
    /// Its place among the choices moves as engines install and releases come.
    pub engine: Option<String>,
    /// The source control options.
    pub git: GitOptions,
    /// The last thing said about the creation, if any.
    pub status: Option<StatusLine>,
    /// Whether the creation waits for the running engine download.
    pub creating_after_download: bool,
}

impl NewProjectState {
    pub fn new() -> Self {
        let path = dirs::home_dir()
            .map(|h| h.join("KhoraProjects").to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            name: String::new(),
            path,
            engine: None,
            git: GitOptions::default(),
            status: None,
            creating_after_download: false,
        }
    }

    /// Returns the engine chosen among `choices`, if it is still offered.
    pub(crate) fn chosen<'a>(&self, choices: &'a [EngineChoice]) -> Option<&'a EngineChoice> {
        match &self.engine {
            Some(version) => choices.iter().find(|choice| choice.version() == version),
            None => choices.first(),
        }
    }
}

impl Default for NewProjectState {
    fn default() -> Self {
        Self::new()
    }
}
