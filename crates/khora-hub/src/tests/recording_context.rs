// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `RecordingContext`: an app context that counts the frames asked for.

use khora_sdk::tool_ui::{AppContext, FontPack, UiBuilder, UiTheme};

/// An app context that paints nothing and counts the frames asked for.
#[derive(Default)]
pub(crate) struct RecordingContext {
    /// How many times a frame was asked for.
    pub(crate) repaints: usize,
}

impl AppContext for RecordingContext {
    fn central(&mut self, _f: &mut dyn FnMut(&mut dyn UiBuilder)) {}

    fn set_theme(&mut self, _theme: &UiTheme) {}

    fn set_fonts(&mut self, _pack: &FontPack) {}

    fn screen_size(&self) -> [f32; 2] {
        [1100.0, 720.0]
    }

    fn request_repaint(&mut self) {
        self.repaints += 1;
    }
}
