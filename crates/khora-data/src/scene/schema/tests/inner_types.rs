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

//! Inner types: a nested struct, an option, a sequence, a map.

use super::*;

mod nested_base {
    use super::*;
    #[derive(Deserialize)]
    pub struct Inner {
        pub x: f32,
    }
    #[derive(Deserialize)]
    pub struct Outer {
        pub inner: Inner,
        pub maybe: Option<Inner>,
        pub many: Vec<Inner>,
        pub keyed: BTreeMap<String, Inner>,
    }
    #[derive(Deserialize)]
    pub struct Wrapped {
        pub opt: Option<u32>,
        pub list: Vec<u32>,
        pub table: HashMap<u32, u32>,
    }
}
mod nested_changed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Inner {
        pub x: f64,
    }
    #[derive(Deserialize)]
    pub struct Outer {
        pub inner: Inner,
        pub maybe: Option<Inner>,
        pub many: Vec<Inner>,
        pub keyed: BTreeMap<String, Inner>,
    }
}
mod option_changed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Wrapped {
        pub opt: Option<i32>,
        pub list: Vec<u32>,
        pub table: HashMap<u32, u32>,
    }
}
mod seq_changed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Wrapped {
        pub opt: Option<u32>,
        pub list: Vec<u64>,
        pub table: HashMap<u32, u32>,
    }
}
mod map_changed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Wrapped {
        pub opt: Option<u32>,
        pub list: Vec<u32>,
        pub table: HashMap<u32, String>,
    }
}

/// A nested struct's field, the `T` of an `Option<T>`, of a `Vec<T>`, the
/// value type of a map: each is part of the schema.
#[test]
fn a_changed_inner_type_changes_the_fingerprint() {
    assert_differ::<nested_base::Outer, nested_changed::Outer>("a nested struct's field");
    assert_differ::<nested_base::Wrapped, option_changed::Wrapped>("an option's inner type");
    assert_differ::<nested_base::Wrapped, seq_changed::Wrapped>("a vec's element type");
    assert_differ::<nested_base::Wrapped, map_changed::Wrapped>("a map's value type");
}

/// Only the inner type of an option tells two options apart: the option
/// itself is traced as present, not left as an opaque `option`.
#[test]
fn an_option_and_a_sequence_trace_their_inner_types() {
    let text = schema_of::<nested_base::Wrapped>().to_string();
    assert_eq!(
        text,
        "struct Wrapped{opt:option<u32>,list:seq<u32>,table:map<u32,u32>}"
    );
}
