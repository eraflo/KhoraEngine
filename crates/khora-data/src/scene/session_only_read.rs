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

//! What a load does with a value only a session holds, read from its record.

/// What a load does with a value only a session holds, read from its record.
///
/// Which values those are, the record reader says as it reads them
/// ([`ReferenceReader::read_session_only`](super::record::ReferenceReader::read_session_only)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionOnlyRead {
    /// Refused: a scene or a game save names what no file holds.
    ///
    /// The value is dropped from its entity and reported
    /// [`ReportKind::Dropped`](super::record::ReportKind::Dropped).
    Refused,
    /// Kept: a snapshot is read back in the session that wrote it, and a copy
    /// made within the session never left it.
    Kept,
}

impl SessionOnlyRead {
    /// Returns whether the load refuses a value read, given whether it holds
    /// what only a session holds.
    pub(super) fn refuses(self, session_only: bool) -> bool {
        self == Self::Refused && session_only
    }
}
