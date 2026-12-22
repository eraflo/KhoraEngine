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

//! What an instance says of itself, whatever ran it.

use khora_core::script::RecordedFault;

use crate::script::Instance;

/// **The fault an instance holds is what disables it**: a fresh one is
/// enabled, one holding a fault is disabled, and clearing it enables it again.
#[test]
fn an_instance_is_disabled_by_the_fault_it_holds() {
    let mut instance = Instance::default();
    assert!(!instance.is_disabled(), "a fresh instance runs");

    instance.fault = Some(RecordedFault {
        fingerprint: 7,
        reason: "divided by zero".to_owned(),
    });
    assert!(instance.is_disabled(), "it holds a fault");

    instance.fault = None;
    assert!(!instance.is_disabled(), "its fault was cleared");
}
