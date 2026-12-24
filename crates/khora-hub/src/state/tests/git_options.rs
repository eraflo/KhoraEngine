// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! What the New Project form offers of source control before it is touched.

use crate::state::GitOptions;

/// **A new form asks for a local repository alone**; a GitHub one, once asked
/// for, is private, pushed to, and named after the project.
#[test]
fn a_new_form_asks_for_a_local_repository_alone() {
    let git = GitOptions::default();

    assert!(git.init, "a repository is initialized");
    assert!(!git.remote, "none is created on GitHub");
    assert_eq!(git.repo_name, "", "named after the project");
    assert!(git.private);
    assert!(git.push);
}
