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

//! The registered components' traces.

use super::*;

/// A registration's trace is made once and kept: every call returns the same
/// trace, that of the mirror the component is saved through.
#[test]
fn a_component_is_traced_once() {
    use crate::ecs::SerializableTransform;
    use crate::scene::registration_of;

    let transform = registration_of("Transform").expect("Transform is registered");
    let first = (transform.traced)();
    assert!(
        std::ptr::eq(first, (transform.traced)()),
        "a second call traced the component again"
    );
    let mirror = schema_of::<SerializableTransform>();
    assert_eq!(first.summary, TraceSummary::of(&mirror));
    assert_eq!(first.typing.schema(), &mirror);
}
