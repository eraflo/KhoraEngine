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

//! Doubles the engine's tests share, each once, written against the traits of `khora-core`.
//!
//! - [`FakeGpu`]: a graphics device that records what it is asked, and can refuse it.
//! - [`FakePipelines`]: a pipeline system that answers every request and keeps its spec.
//!
//! A crate takes this one as a dev-dependency: nothing the engine ships holds it.

mod gpu;
mod pipelines;

pub use gpu::{
    Ask, Attachment, BoundResource, Draw, Event, FakeGpu, GpuKind, GpuObject, Made, RecordedPass,
    SetBindGroup, Start, TextureCopy, Upload, Write, LANE_OWNED,
};
pub use pipelines::{FakePipelines, InlineLayout, PIPELINE_SYSTEM_IDS};
