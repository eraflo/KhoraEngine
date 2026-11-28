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

//! Types that contain themselves.

use super::*;

mod recursive {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub value: u32,
        pub children: Vec<Node>,
    }
    #[derive(Deserialize)]
    pub enum Tree {
        Leaf(u32),
        Branch(Box<Tree>, Box<Tree>),
    }
    #[derive(Deserialize)]
    pub struct List {
        pub value: u8,
        pub next: Option<Box<List>>,
    }
    #[derive(Deserialize)]
    pub struct Ping {
        pub pong: Option<Box<Pong>>,
    }
    #[derive(Deserialize)]
    pub struct Pong {
        pub pings: Vec<Ping>,
    }
}
mod recursive_changed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Node {
        pub value: u64,
        pub children: Vec<Node>,
    }
}

/// A type that contains itself — through a vec, a box, an option, or another
/// type — traces in finite time, and still tells a changed leaf apart.
#[test]
fn a_recursive_type_terminates() {
    assert_eq!(
        schema_of::<recursive::Node>().to_string(),
        "struct Node{value:u32,children:seq<Node>}"
    );
    let tree = schema_of::<recursive::Tree>().to_string();
    assert!(tree.starts_with("enum Tree{"), "{tree}");
    let list = schema_of::<recursive::List>().to_string();
    assert!(list.contains("option<List>"), "{list}");
    let ping = schema_of::<recursive::Ping>().to_string();
    assert!(ping.contains("Pong"), "{ping}");
    assert_eq!(
        fingerprint::<recursive::Node>(),
        fingerprint::<recursive::Node>()
    );
    assert_differ::<recursive::Node, recursive_changed::Node>("a recursive type's leaf");
}
