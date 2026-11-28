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

//! How the tracer hands a struct, a tuple or a variant its fixed elements,
//! each in its slot.

use serde::de::{DeserializeSeed, SeqAccess};

use super::tracer::{child, Slot, TraceError, Tracer};
use super::{Format, Key};

/// The fixed elements of a struct, a tuple or a variant, each in its slot.
pub(super) struct Elements<'t, 's, 'f> {
    pub(super) tracer: &'t mut Tracer<'s>,
    pub(super) parent: Slot,
    pub(super) owner: Key,
    pub(super) variant: &'static str,
    /// The fields' names, for a struct's or a struct variant's; empty for a tuple's.
    pub(super) names: &'static [&'static str],
    pub(super) next: usize,
    pub(super) count: usize,
    pub(super) formats: &'f mut Vec<Format>,
}

impl<'de> SeqAccess<'de> for Elements<'_, '_, '_> {
    type Error = TraceError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, TraceError> {
        if self.next == self.count {
            return Ok(None);
        }
        let position = self.next;
        let slot = child(self.parent, self.owner, self.variant, position);
        self.next += 1;
        let result = self
            .tracer
            .at(slot, |tracer| seed.deserialize(&mut *tracer));
        self.formats
            .push(std::mem::replace(&mut self.tracer.out, Format::Unknown));
        if matches!(result, Err(TraceError::Message(_))) && self.tracer.refused_at.is_none() {
            self.tracer.refused_at = self.field(position);
        }
        result.map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.count - self.next)
    }
}

impl Elements<'_, '_, '_> {
    /// Describes the field at `position` for a person, `None` for a tuple's element.
    ///
    /// A struct reading a field under older names lists them beside the
    /// current ones, so the name at a position is the field's only when no
    /// earlier field has older names.
    fn field(&self, position: usize) -> Option<String> {
        let name = self.names.get(position)?;
        let owner = self.owner.0;
        Some(if self.variant.is_empty() {
            format!("the field `{name}` of `{owner}`")
        } else {
            format!("the field `{name}` of `{owner}::{}`", self.variant)
        })
    }
}
