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

//! [`TraceSummary`], what a trace says of a saved form's shape.

use super::shape_refusal::shape_refusal;
use super::Schema;

/// What a trace says of a saved form's shape: whether it is complete, and what
/// kept it from being so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceSummary {
    /// Whether every value of the saved form was traced.
    pub complete: bool,
    /// The first shape the saved form holds that only a self-describing input
    /// can read, described for a person: see [`Schema::unsupported_shape`].
    pub unsupported: Option<String>,
    /// The first field whose value refused every value the trace answered,
    /// described for a person: see [`Schema::stopped_at`].
    pub stopped_at: Option<String>,
}

impl TraceSummary {
    /// Returns what `schema` says of its type's shape.
    pub fn of(schema: &Schema) -> Self {
        Self {
            complete: schema.is_complete(),
            unsupported: schema.unsupported_shape().map(str::to_owned),
            stopped_at: schema.stopped_at().map(str::to_owned),
        }
    }

    /// Returns the boot's refusal of `saved`, a saved value named for a person.
    ///
    /// One sentence, `None` when the trace is complete. The first problem is
    /// named: a shape only a self-describing input reads, else the field where
    /// the trace stopped, when it is known.
    pub fn refusal(&self, saved: &str) -> Option<String> {
        if let Some(shape) = &self.unsupported {
            return Some(shape_refusal(saved, shape));
        }
        if self.complete {
            return None;
        }
        let at = self
            .stopped_at
            .as_ref()
            .map_or_else(String::new, |field| format!(", stopping at {field}"));
        Some(format!(
            "the saved form of {saved} could not be traced in full{at}: the assets and the \
             entities it names would not all be known, so each type it holds must read \
             any value of the shape it declares"
        ))
    }
}
