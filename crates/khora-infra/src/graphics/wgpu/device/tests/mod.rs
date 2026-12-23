// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The device's tests: its buffer descriptors, its capabilities, how it
//! holds up when many threads call it at once, the render passes its encoders
//! begin, the pipelines it builds and replaces, the copies they record between
//! textures, the view formats a texture may be read in, and the video memory
//! the platform gives it.

mod buffer_descriptor;
mod caps;
mod concurrency;
mod pipelines;
mod render_pass;
mod texture_copy;
mod texture_view_formats;
mod vram;
