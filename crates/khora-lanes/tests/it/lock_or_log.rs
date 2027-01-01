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

//! `lock_or_log!`, expanded from another crate.

fn lock_or_log_with_default(m: &std::sync::Mutex<u32>) -> u32 {
    let guard = khora_lanes::lock_or_log!(m.lock(), "lock_or_log::with_default", 0);
    *guard
}

fn lock_or_log_without_default(m: &std::sync::Mutex<u32>, out: &mut u32) {
    let guard = khora_lanes::lock_or_log!(m.lock(), "lock_or_log::without_default");
    *out = *guard;
}

#[test]
fn a_sound_lock_gives_its_guard_with_or_without_a_default() {
    let m = std::sync::Mutex::new(7);
    assert_eq!(lock_or_log_with_default(&m), 7);
    let mut out = 0;
    lock_or_log_without_default(&m, &mut out);
    assert_eq!(out, 7);
}
