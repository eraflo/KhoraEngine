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

//! How many component rows a frame's scripts read.

/// The component rows a frame's scripts read, projected for them and swept by their queries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowsRead {
    /// The component rows the frame's view projected for scripts to read —
    /// what the reads cost, made visible.
    pub projected: usize,
    /// The rows the frame's queries took: the work of its systems' sweeps,
    /// which the instance count alone does not price.
    pub swept: usize,
}
