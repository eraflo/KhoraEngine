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

//! The stamps a running game spawns from, published in the `Runtime`.

use std::sync::Arc;

use super::super::StampSource;

/// Where the frame boundary reads the stamps a script spawns: a `Runtime`
/// resource. Without one, every stamp spawn is refused.
pub struct StampLibrary(pub Arc<dyn StampSource + Send + Sync>);
