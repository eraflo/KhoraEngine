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

//! The filter that has criterion run chosen benches alone.

/// Returns a regex matching each of `names` whole, and no other name.
pub fn exactly<N: AsRef<str>>(names: &[N]) -> String {
    let mut filter = String::from("^(?:");
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            filter.push('|');
        }
        for character in name.as_ref().chars() {
            if r"\.+*?()|[]{}^$#&-~".contains(character) {
                filter.push('\\');
            }
            filter.push(character);
        }
    }
    filter + ")$"
}
