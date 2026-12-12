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

//! The GPU as its copies are made on it off the frame: the device ([`Gpu`]),
//! what its kind of work reaches ([`GpuReach`]) and the samplers the copies
//! share ([`SharedSamplers`]).

mod gpu;
mod gpu_reach;
mod shared_samplers;

pub use gpu::Gpu;
pub use gpu_reach::GpuReach;
pub use shared_samplers::SharedSamplers;
