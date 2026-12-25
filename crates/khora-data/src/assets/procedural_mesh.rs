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

//! The saved forms of a [`ProceduralMesh`]: its primitive and its parameters.

use std::sync::OnceLock;

use khora_core::asset::{ProceduralMesh, ProceduralMeshKind};
use khora_core::problems::ProblemSeverity;
use khora_core::renderer::api::gpu_scene::Mesh;
use serde::{Deserialize, Serialize};

use super::{LocalSourceRegistration, SavedLocalSource};
use crate::ecs::FieldProblem;
use crate::scene::positional::{from_positional, to_positional};
use crate::scene::record::{
    resolve, to_record, Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry,
    VariantPayload,
};
use crate::scene::schema::{schema_of, TraceSummary};

/// The path of a procedural mesh's parameters in its reference's JSON form.
const PARAMS_FIELD: &str = "Procedural.params";

/// A procedural mesh as a file holds it: its uuid is derived again on load.
#[derive(Serialize, Deserialize)]
#[serde(rename = "ProceduralMesh")]
struct SavedProcedural {
    kind: ProceduralMeshKind,
    params: [f32; 4],
}

impl SavedProcedural {
    /// Returns the saved form of `mesh`.
    fn of(mesh: &ProceduralMesh) -> Self {
        Self {
            kind: mesh.kind(),
            params: mesh.params(),
        }
    }

    /// Returns the procedural mesh saved, named by its content again.
    fn into_source(self) -> ProceduralMesh {
        ProceduralMesh::new(self.kind, self.params)
    }
}

inventory::submit!(LocalSourceRegistration::of::<Mesh, ProceduralMesh>());

impl SavedLocalSource<Mesh> for ProceduralMesh {
    fn to_payload(
        &self,
        references: &mut dyn ReferenceWriter,
    ) -> Result<VariantPayload, RecordError> {
        match to_record(&SavedProcedural::of(self), references)? {
            Record::Struct { fields, .. } => Ok(VariantPayload::Struct(fields)),
            other => Err(RecordError(format!(
                "a procedural mesh is recorded as a struct, not {other:?}"
            ))),
        }
    }

    fn from_payload(
        payload: &Record,
        references: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<ReportEntry>), RecordError> {
        let (saved, report) = resolve::<SavedProcedural>(payload, references)?;
        Ok((saved.into_source(), report))
    }

    fn to_positional(
        &self,
        out: &mut Vec<u8>,
        references: &mut dyn ReferenceWriter,
    ) -> Result<(), RecordError> {
        to_positional(&SavedProcedural::of(self), out, references)
    }

    fn from_positional(
        bytes: &[u8],
        references: &mut dyn ReferenceReader,
    ) -> Result<Self, RecordError> {
        from_positional::<SavedProcedural>(bytes, references).map(SavedProcedural::into_source)
    }

    fn traced() -> &'static TraceSummary {
        static TRACED: OnceLock<TraceSummary> = OnceLock::new();
        TRACED.get_or_init(|| TraceSummary::of(&schema_of::<SavedProcedural>()))
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        serde_json::to_value(SavedProcedural::of(self)).ok()
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        serde_json::from_value::<SavedProcedural>(value.clone())
            .map(SavedProcedural::into_source)
            .map_err(|error| error.to_string())
    }

    fn problems(&self) -> Vec<FieldProblem> {
        let problem = self.check().err().map(|problem| FieldProblem {
            field: PARAMS_FIELD,
            severity: ProblemSeverity::Error,
            message: problem.to_string(),
        });
        problem.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A procedural mesh's summary is that of its saved form's schema.
    #[test]
    fn a_procedural_mesh_summary_is_that_of_its_saved_form() {
        assert_eq!(
            <ProceduralMesh as SavedLocalSource<Mesh>>::traced(),
            &TraceSummary::of(&schema_of::<SavedProcedural>())
        );
    }

    /// Parameters nothing is built from are one problem, on the field the
    /// reference's JSON form holds them in; usable ones are none.
    #[test]
    fn unusable_parameters_are_a_problem_on_their_field() {
        let sphere =
            |segments| ProceduralMesh::new(ProceduralMeshKind::Sphere, [1.0, segments, 8.0, 0.0]);
        assert_eq!(SavedLocalSource::<Mesh>::problems(&sphere(16.0)), vec![]);

        let problems = SavedLocalSource::<Mesh>::problems(&sphere(65536.0));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].severity, ProblemSeverity::Error);
        assert!(problems[0].message.contains("65536"), "{problems:?}");

        let reference = crate::ecs::AssetRef::<Mesh>::Local(sphere(65536.0));
        let json = serde_json::to_value(&reference).expect("the reference has a JSON form");
        let pointer = format!("/{}", problems[0].field.replace('.', "/"));
        assert!(json.pointer(&pointer).is_some(), "{pointer} in {json}");
    }
}
