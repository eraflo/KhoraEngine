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

//! The registered components' fingerprints.

use super::*;

/// Every registered component traces to a stable fingerprint, and no two share one.
#[test]
fn every_registration_has_its_own_fingerprint() {
    let mut seen: HashMap<u64, &'static str> = HashMap::new();
    let mut count = 0;
    for reg in inventory::iter::<ComponentRegistration> {
        let first = (reg.traced)().summary.fingerprint;
        assert_eq!(
            first,
            (reg.traced)().summary.fingerprint,
            "{}: not stable",
            reg.type_name
        );
        if let Some(other) = seen.insert(first, reg.type_name) {
            panic!(
                "`{}` and `{other}` share the fingerprint {first:#x}",
                reg.type_name
            );
        }
        count += 1;
    }
    assert!(count >= 30, "only {count} registrations were traced");
}

/// A derived registration's fingerprint is that of the mirror a snapshot
/// writes the component through.
#[test]
fn a_registration_fingerprints_its_mirror() {
    use crate::ecs::{SerializableName, SerializableTransform};
    use crate::scene::registration_of;

    let transform = registration_of("Transform").expect("Transform is registered");
    assert_eq!(
        (transform.traced)().summary.fingerprint,
        fingerprint::<SerializableTransform>()
    );
    let name = registration_of("Name").expect("Name is registered");
    assert_eq!(
        (name.traced)().summary.fingerprint,
        fingerprint::<SerializableName>()
    );
}

/// A registration's trace is made once and kept: every call returns the same
/// summary, whose fingerprint is that of the mirror a snapshot writes.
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
    assert_eq!(
        first.summary.fingerprint,
        fingerprint::<SerializableTransform>()
    );
    assert_eq!(
        first.summary,
        TraceSummary::of(&schema_of::<SerializableTransform>())
    );
}
