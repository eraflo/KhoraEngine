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

//! [`MadeOffFrame`]: a residency whose copies its device's kind of work makes off the frame.

use khora_core::residency::Residency;

use crate::residency::runner::{Copies, CopyDevice};

/// A residency whose copies are made off the frame, on what its device's kind of work reaches.
pub trait MadeOffFrame: Residency {
    /// The device its copies are made on.
    type Device: CopyDevice;

    /// Returns the target a copy is made on off the frame, from what the device's kind reaches and the copies it reads.
    ///
    /// `copies` resolves a copy made earlier in the same pass, not landed yet,
    /// as well as those the store holds.
    fn copy_target<'a>(
        reach: &<Self::Device as CopyDevice>::Reach<'a>,
        copies: Copies<'a>,
    ) -> Self::Target<'a>;
}
