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

//! [`ProceduralMeshProblem`], why a procedural mesh's parameters make no mesh.

/// Why the parameters of a [`ProceduralMesh`](crate::asset::ProceduralMesh) make no mesh.
///
/// `Display` says it in plain English, naming the value: `radius must be a
/// finite number greater than 0 (it is 0)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProceduralMeshProblem {
    /// A length that is not a finite number greater than 0.
    Length {
        /// The parameter's name: `size` or `radius`.
        name: &'static str,
        /// The value it holds.
        value: f32,
    },
    /// A plane's height that is NaN or infinite.
    Height {
        /// The height.
        value: f32,
    },
    /// A count of divisions outside what a sphere is built with.
    Count {
        /// The parameter's name: `segments` or `rings`.
        name: &'static str,
        /// The value it holds.
        value: f32,
        /// The smallest count that closes the sphere.
        min: u32,
        /// The largest count the engine builds.
        max: u32,
    },
}

impl std::fmt::Display for ProceduralMeshProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Length { name, value } => write!(
                f,
                "{name} must be a finite number greater than 0 (it is {value})"
            ),
            Self::Height { value } => write!(f, "y must be a finite number (it is {value})"),
            Self::Count {
                name,
                value,
                min,
                max,
            } => write!(f, "{name} must be between {min} and {max} (it is {value})"),
        }
    }
}

impl std::error::Error for ProceduralMeshProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each problem names its parameter, its value, and the bounds broken.
    #[test]
    fn a_problem_names_the_value_and_its_bounds() {
        let count = ProceduralMeshProblem::Count {
            name: "segments",
            value: 65536.0,
            min: 3,
            max: 512,
        };
        assert_eq!(
            count.to_string(),
            "segments must be between 3 and 512 (it is 65536)"
        );
        let length = ProceduralMeshProblem::Length {
            name: "radius",
            value: 0.0,
        };
        assert_eq!(
            length.to_string(),
            "radius must be a finite number greater than 0 (it is 0)"
        );
        let height = ProceduralMeshProblem::Height { value: f32::NAN };
        assert_eq!(height.to_string(), "y must be a finite number (it is NaN)");
    }
}
