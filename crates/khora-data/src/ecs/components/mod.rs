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

mod asset_ref;
mod audio;
mod camera;
mod children;
mod dormant;
mod global_transform;
mod imprint;
mod light;
mod member;
mod name;
mod parent;
mod physics;
mod simulated;
mod simulated_transform;
mod tag;
mod teleported;
mod transform;
mod traveller;

#[doc(hidden)]
pub use asset_ref::__forms as __asset_ref_forms;
pub use asset_ref::{component_of, AssetRef, AssetRefComponent};
pub use audio::*;
pub use camera::*;
pub use children::*;
pub use dormant::*;
pub use global_transform::*;
pub use imprint::*;
pub use light::*;
pub use member::*;
pub use name::*;
pub use parent::*;
pub use physics::*;
pub use simulated::*;
pub use simulated_transform::*;
pub use tag::*;
pub use teleported::*;
pub use transform::*;
pub use traveller::*;
