// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! What a form's status line tells.

use crate::state::StatusLine;

/// **A line `done` tells a success, a `problem` does not**; both keep their text.
#[test]
fn a_line_done_tells_a_success_and_a_problem_does_not() {
    let done = StatusLine::done("Created at /projects/ember");
    assert_eq!(done.text, "Created at /projects/ember");
    assert!(done.success);

    let problem = StatusLine::problem(String::from("Pick an engine."));
    assert_eq!(problem.text, "Pick an engine.");
    assert!(!problem.success);
}
