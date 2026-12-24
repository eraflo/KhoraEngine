// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `StatusLine`: the last thing a form says of what it was asked to do.

/// The last thing a form says of what it was asked to do.
pub struct StatusLine {
    /// What it says.
    pub text: String,
    /// Whether it tells a success.
    pub success: bool,
    /// Whether it holds only until the running engine download ends.
    pub while_downloading: bool,
}

impl StatusLine {
    /// Returns a line telling a success.
    pub(crate) fn done(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            success: true,
            while_downloading: false,
        }
    }

    /// Returns a line telling a problem.
    pub(crate) fn problem(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            success: false,
            while_downloading: false,
        }
    }

    /// Returns a line that holds only until the running engine download ends.
    pub(crate) fn while_downloading(text: impl Into<String>) -> Self {
        Self {
            while_downloading: true,
            ..Self::problem(text)
        }
    }
}
