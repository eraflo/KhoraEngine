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

//! [`CopyDevice`]: a device whose copies are made off the frame.

use khora_core::residency::DeviceClass;
use khora_core::Runtime;

/// A device whose copies are made off the frame, by the kind of work its domain registers.
pub trait CopyDevice: 'static {
    /// What that kind of work reads to make a copy on the device.
    type Reach<'a>;
    /// The class of the device: the `DEVICE` of every residency made on it.
    const CLASS: DeviceClass;

    /// Returns whether `runtime` holds all its kind of work reaches, so a copy
    /// filed for it is made; `true` by default.
    ///
    /// While it is not, its residencies make their copies on the frame: a copy
    /// filed then would wait for a reach that may never come.
    fn ready(runtime: &Runtime) -> bool {
        let _ = runtime;
        true
    }
}
