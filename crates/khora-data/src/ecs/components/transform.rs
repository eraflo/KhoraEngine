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

use khora_core::math::{AffineTransform, Mat4, Quaternion, Vec3, Vec4};
use khora_macros::Component;

/// An entity's authored position, rotation and scale, relative to its `Parent` or the world.
///
/// This is the pose to edit; the engine composes it into the `GlobalTransform`.
/// A simulated body's pose lives in `SimulatedTransform` instead.
#[derive(Debug, Clone, Copy, PartialEq, Component)]
#[component(domain = Spatial)]
pub struct Transform {
    /// The position, in world units, in the parent's space.
    #[component(tolerance = 0.0001)]
    pub translation: Vec3,
    /// The rotation, as a unit quaternion.
    #[component(tolerance = 0.0001)]
    pub rotation: Quaternion,
    /// The scale along each local axis; `1` leaves the size unchanged.
    #[component(tolerance = 0.0001)]
    pub scale: Vec3,
}

impl Transform {
    /// Creates a `Transform` from a translation, a rotation and a scale.
    pub fn new(translation: Vec3, rotation: Quaternion, scale: Vec3) -> Self {
        Self {
            translation,
            rotation,
            scale,
        }
    }

    /// Creates a `Transform` that only translates.
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            rotation: Quaternion::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Creates the identity `Transform`: at the origin, unrotated, unscaled.
    pub fn identity() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quaternion::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Returns the matrix that scales, then rotates, then translates.
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_translation(self.translation)
            * Mat4::from_quat(self.rotation)
            * Mat4::from_scale(self.scale)
    }

    /// Splits `matrix` into a translation, a rotation and a scale, mirrored as `like` is.
    ///
    /// `None` for one that has no size or no place. A mirrored matrix has several decompositions — (1, 1, −1) is also
    /// (−1, 1, 1) after a half turn — and they draw the same. The one kept is the
    /// one with the signs of `like`, so a mirrored crate set
    /// down keeps the numbers its author typed; the first axis takes the mirror
    /// when those signs differ.
    pub(crate) fn from_mat4(matrix: Mat4, like: &Transform) -> Option<Transform> {
        let affine = AffineTransform::from(matrix);
        let lengths = affine.scale();
        if !(lengths.min_element() > f32::EPSILON && lengths.length().is_finite()) {
            return None;
        }
        let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
        let mut signs = Vec3::new(sign(like.scale.x), sign(like.scale.y), sign(like.scale.z));
        let mirrored = matrix.determinant() < 0.0;
        if (signs.x * signs.y * signs.z < 0.0) != mirrored {
            signs = Vec3::new(if mirrored { -1.0 } else { 1.0 }, 1.0, 1.0);
        }
        let scale = Vec3::new(
            lengths.x * signs.x,
            lengths.y * signs.y,
            lengths.z * signs.z,
        );
        let axis = |column: usize, by: f32| {
            let c = matrix.cols[column];
            Vec4::new(c.x / by, c.y / by, c.z / by, 0.0)
        };
        let basis = Mat4::from_cols(
            axis(0, scale.x),
            axis(1, scale.y),
            axis(2, scale.z),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        );
        let rotation = Quaternion::from_rotation_matrix(&basis).normalize();
        Some(Transform::new(affine.translation(), rotation, scale))
    }
}

impl Default for Transform {
    /// Returns the identity `Transform`.
    fn default() -> Self {
        Self::identity()
    }
}
