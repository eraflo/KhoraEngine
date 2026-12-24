// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `GitOptions`: the source control options of the New Project form.

/// The source control options of the New Project form.
pub struct GitOptions {
    /// Whether to initialize a git repository.
    pub init: bool,
    /// Whether to create a GitHub repository too.
    pub remote: bool,
    /// The GitHub repository's name; empty for the project's.
    pub repo_name: String,
    /// Whether the GitHub repository is private.
    pub private: bool,
    /// Whether to push the initial commit.
    pub push: bool,
}

impl Default for GitOptions {
    fn default() -> Self {
        Self {
            init: true,
            remote: false,
            repo_name: String::new(),
            private: true,
            push: true,
        }
    }
}
