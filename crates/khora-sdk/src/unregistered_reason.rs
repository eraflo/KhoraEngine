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

//! [`UnregisteredReason`], why a value made in code has no registration storing it.

/// Why no registration stores a value [`GameWorld::add_asset`](crate::GameWorld::add_asset) refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnregisteredReason {
    /// No value of the kind is registered: bind its values to their type with
    /// `inventory::submit!(AssetValueRegistration::of::<A>())`.
    NotRegistered,
    /// The kind's values are registered as another type: the kind is bound
    /// already, and a value of this type is not one of them.
    OtherType,
}
