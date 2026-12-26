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

//! [`Tolerated`], the values a difference can be measured on.

use crate::math::{LinearRgba, Quaternion, Vec2, Vec3, Vec4};

/// A value whose field can declare a tolerance, under which a difference is none.
///
/// Measured on each of its numbers; on a rotation, as the angle in radians.
#[diagnostic::on_unimplemented(
    message = "no difference is measured on `{Self}`, so it takes no tolerance",
    label = "only a float, a vector, a rotation or a colour takes `tolerance`"
)]
pub trait Tolerated {}

impl Tolerated for f32 {}
impl Tolerated for f64 {}
impl Tolerated for Vec2 {}
impl Tolerated for Vec3 {}
impl Tolerated for Vec4 {}
impl Tolerated for Quaternion {}
impl Tolerated for LinearRgba {}
