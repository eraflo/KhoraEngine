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

//! [`ProceduralMesh`], a mesh a reference carries as a primitive and its parameters.

use crate::asset::{
    AssetUUID, ContentHasher, LocalSource, ProceduralMeshKind, ProceduralMeshProblem,
};
use crate::renderer::api::gpu_scene::{create_cube, create_plane, create_sphere, Mesh};

/// The fewest segments that close a sphere around its axis.
const MIN_SEGMENTS: u32 = 3;
/// The fewest rings between a sphere's poles.
const MIN_RINGS: u32 = 2;
/// The most segments, and the most rings, a sphere is built with.
///
/// Some 263,000 vertices when both reach it, under what one imported glTF may
/// hold.
const MAX_DIVISIONS: u32 = 512;

/// A primitive and its parameters, named by its content.
///
/// Equal primitives share one uuid, hence one copy in the asset store and on
/// a device; nothing else can name it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProceduralMesh {
    kind: ProceduralMeshKind,
    params: [f32; 4],
    uuid: AssetUUID,
}

impl ProceduralMesh {
    /// Returns the primitive `kind` with `params`, its uuid derived from both.
    ///
    /// Unused parameter slots are zero: cube `[size]`, plane `[size, y]`,
    /// sphere `[radius, segments, rings]`.
    pub fn new(kind: ProceduralMeshKind, params: [f32; 4]) -> Self {
        let mut hasher = ContentHasher::new();
        hasher.write_str("ProceduralMesh");
        hasher.write_str(kind.name());
        for param in params {
            hasher.write_f32(param);
        }
        Self {
            kind,
            params,
            uuid: hasher.uuid(),
        }
    }

    /// Returns a cube of side 1, the mesh an entity is given by default.
    pub fn unit_cube() -> Self {
        Self::new(ProceduralMeshKind::Cube, [1.0, 0.0, 0.0, 0.0])
    }

    /// Returns the primitive generated.
    pub fn kind(&self) -> ProceduralMeshKind {
        self.kind
    }

    /// Returns the primitive's parameters, unused slots zero.
    pub fn params(&self) -> [f32; 4] {
        self.params
    }

    /// Checks that the engine builds a mesh from the parameters.
    ///
    /// A size or a radius is finite and greater than 0, a plane's height is
    /// finite, and a sphere has 3 to 512 segments and 2 to 512 rings (a
    /// fraction is dropped). An unused slot is never looked at.
    ///
    /// # Errors
    /// The first parameter out of its bounds.
    pub fn check(&self) -> Result<(), ProceduralMeshProblem> {
        let [a, b, c, _] = self.params;
        match self.kind {
            ProceduralMeshKind::Cube => check_length("size", a),
            ProceduralMeshKind::Plane => {
                check_length("size", a)?;
                if b.is_finite() {
                    Ok(())
                } else {
                    Err(ProceduralMeshProblem::Height { value: b })
                }
            }
            ProceduralMeshKind::Sphere => {
                check_length("radius", a)?;
                check_count("segments", b, MIN_SEGMENTS)?;
                check_count("rings", c, MIN_RINGS)
            }
        }
    }
}

impl LocalSource<Mesh> for ProceduralMesh {
    const VARIANT: &'static str = "Procedural";

    fn uuid(&self) -> AssetUUID {
        self.uuid
    }

    fn build(&self) -> Result<Mesh, String> {
        self.check().map_err(|problem| problem.to_string())?;
        let [a, b, c, _] = self.params;
        Ok(match self.kind {
            ProceduralMeshKind::Cube => create_cube(a),
            ProceduralMeshKind::Plane => create_plane(a, b),
            ProceduralMeshKind::Sphere => create_sphere(a, b as u32, c as u32),
        })
    }
}

/// Checks that `value`, the parameter `name`, is a length a mesh is built with.
fn check_length(name: &'static str, value: f32) -> Result<(), ProceduralMeshProblem> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(ProceduralMeshProblem::Length { name, value })
    }
}

/// Checks that `value`, the parameter `name`, counts `min` to [`MAX_DIVISIONS`] divisions.
fn check_count(name: &'static str, value: f32, min: u32) -> Result<(), ProceduralMeshProblem> {
    // The cast saturates, and takes NaN to 0: neither passes.
    if (min..=MAX_DIVISIONS).contains(&(value as u32)) {
        Ok(())
    } else {
        Err(ProceduralMeshProblem::Count {
            name,
            value,
            min,
            max: MAX_DIVISIONS,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equal parameters give one uuid; other parameters or another primitive another.
    #[test]
    fn a_procedural_mesh_is_named_by_its_content() {
        let sphere = |segments: f32| {
            ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, segments, 8.0, 0.0])
        };
        assert_eq!(sphere(16.0).uuid(), sphere(16.0).uuid());
        assert_ne!(sphere(16.0).uuid(), sphere(32.0).uuid());
        assert_ne!(
            ProceduralMesh::new(ProceduralMeshKind::Cube, [1.0, 0.0, 0.0, 0.0]).uuid(),
            ProceduralMesh::new(ProceduralMeshKind::Plane, [1.0, 0.0, 0.0, 0.0]).uuid()
        );
    }

    /// The unit cube is a cube of side 1, and keeps what it was built from.
    #[test]
    fn the_unit_cube_is_a_cube_of_side_one() {
        let cube = ProceduralMesh::unit_cube();
        assert_eq!(cube.kind(), ProceduralMeshKind::Cube);
        assert_eq!(cube.params(), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            cube,
            ProceduralMesh::new(ProceduralMeshKind::Cube, [1.0, 0.0, 0.0, 0.0])
        );
    }

    /// Each primitive builds its own mesh from its parameters.
    #[test]
    fn a_procedural_mesh_builds_its_primitive() {
        let build = |kind, params| {
            ProceduralMesh::new(kind, params)
                .build()
                .expect("usable parameters build")
        };
        let cube = build(ProceduralMeshKind::Cube, [2.0, 0.0, 0.0, 0.0]);
        assert_eq!(cube.positions.len(), 24);
        let plane = build(ProceduralMeshKind::Plane, [4.0, -1.0, 0.0, 0.0]);
        assert!(plane.positions.iter().all(|p| p.y == -1.0));
        let sphere = build(ProceduralMeshKind::Sphere, [1.0, 8.0, 4.0, 0.0]);
        assert_eq!(sphere.positions.len(), 9 * 5);
    }

    /// Parameters no mesh is made of are refused before anything is
    /// allocated, the message naming the parameter.
    #[test]
    fn unusable_parameters_are_refused() {
        use ProceduralMeshKind::{Cube, Plane, Sphere};
        for (kind, params, named) in [
            (Sphere, [1.0, 65536.0, 65536.0, 0.0], "segments"),
            (Sphere, [1.0, f32::INFINITY, 8.0, 0.0], "segments"),
            (Sphere, [1.0, f32::NAN, 8.0, 0.0], "segments"),
            (Sphere, [1.0, -8.0, 8.0, 0.0], "segments"),
            (Sphere, [1.0, 2.0, 8.0, 0.0], "segments"),
            (Sphere, [1.0, 8.0, 513.0, 0.0], "rings"),
            (Sphere, [1.0, 8.0, 1.0, 0.0], "rings"),
            (Sphere, [0.0, 8.0, 8.0, 0.0], "radius"),
            (Cube, [f32::NAN, 0.0, 0.0, 0.0], "size"),
            (Cube, [-1.0, 0.0, 0.0, 0.0], "size"),
            (Plane, [f32::INFINITY, 0.0, 0.0, 0.0], "size"),
            (Plane, [1.0, f32::NAN, 0.0, 0.0], "y must"),
        ] {
            let refused = ProceduralMesh::new(kind, params)
                .build()
                .err()
                .unwrap_or_else(|| panic!("{kind:?} {params:?} was built"));
            assert!(refused.contains(named), "{kind:?} {params:?}: {refused}");
        }
    }

    /// The bounds themselves build, a count's fraction is dropped, and a
    /// slot the primitive does not use is never looked at.
    #[test]
    fn parameters_at_their_bounds_build() {
        let sphere = |segments, rings| {
            ProceduralMesh::new(ProceduralMeshKind::Sphere, [1.0, segments, rings, 0.0])
                .build()
                .map(|mesh| mesh.positions.len())
        };
        assert_eq!(sphere(3.0, 2.0), Ok(4 * 3));
        assert_eq!(sphere(512.0, 512.0), Ok(513 * 513));
        assert_eq!(sphere(8.9, 4.5), Ok(9 * 5));
        let cube = ProceduralMesh::new(ProceduralMeshKind::Cube, [1.0, f32::NAN, 0.0, 0.0]);
        assert_eq!(cube.check(), Ok(()));
    }
}
