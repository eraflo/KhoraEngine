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

//! Enums whose variants have older names: serde lists each name among the
//! variants, and each variant is traced once.

use super::*;

/// The text of `T`'s schema, which must be traced in full.
#[track_caller]
fn complete<T: DeserializeOwned>() -> String {
    let schema = schema_of::<T>();
    assert!(schema.is_complete(), "{schema}");
    assert_eq!(schema.stopped_at(), None, "{schema}");
    schema.to_string()
}

mod first {
    use super::*;
    #[derive(Deserialize)]
    pub enum Drive {
        #[serde(alias = "Zero")]
        Idle,
        Steam {
            heat: f32,
        },
        Oars(u8),
    }
}
mod middle {
    use super::*;
    #[derive(Deserialize)]
    pub enum Drive {
        Idle,
        #[serde(alias = "Zero")]
        Steam {
            heat: f32,
        },
        Oars(u8),
    }
}
mod last {
    use super::*;
    #[derive(Deserialize)]
    pub enum Drive {
        Idle,
        Steam {
            heat: f32,
        },
        #[serde(alias = "Zero")]
        Oars(u8),
    }
}

/// Wherever the older name is, every variant is traced, in declaration order.
#[test]
fn a_variant_with_an_older_name_keeps_its_enum_traced_in_full() {
    assert_eq!(
        complete::<first::Drive>(),
        "enum Drive{Idle|Zero,Steam{heat:f32},Oars(u8)}"
    );
    assert_eq!(
        complete::<middle::Drive>(),
        "enum Drive{Idle,Steam|Zero{heat:f32},Oars(u8)}"
    );
    assert_eq!(
        complete::<last::Drive>(),
        "enum Drive{Idle,Steam{heat:f32},Oars|Zero(u8)}"
    );
}

mod every_kind {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        #[serde(alias = "Zone", alias = "Zone2")]
        Area(f32, u8),
        #[serde(alias = "Rest", alias = "Sleep", alias = "Stop")]
        Off,
        #[serde(alias = "Tall")]
        Rise { by: f32, to: u64 },
        #[serde(alias = "Worn")]
        Set(bool),
    }
}
mod only_one {
    use super::*;
    #[derive(Deserialize)]
    pub enum Lone {
        #[serde(alias = "Zero")]
        Here,
    }
}

/// Several older names on every kind of variant leave as many variants as were declared.
#[test]
fn every_kind_of_variant_may_have_several_older_names() {
    assert_eq!(
        complete::<every_kind::Mode>(),
        "enum Mode{Area|Zone|Zone2(f32,u8),Off|Rest|Sleep|Stop,Rise|Tall{by:f32,to:u64},\
         Set|Worn(bool)}"
    );
    assert_eq!(complete::<only_one::Lone>(), "enum Lone{Here|Zero}");
}

mod nested {
    use super::middle::Drive;
    use super::*;

    #[derive(Deserialize)]
    pub enum Part {
        #[serde(alias = "Zilch")]
        None,
        Engine(Drive),
        Pair {
            left: Drive,
            right: Drive,
        },
        Hold(f32),
    }

    #[derive(Deserialize)]
    pub struct Ship {
        pub parts: Vec<Part>,
        pub spare: Option<Drive>,
        pub crew: i64,
    }
}

/// An enum with older names is traced in full wherever it is held: in a variant
/// of another that has some too, in a sequence, after and before other fields.
#[test]
fn a_nested_enum_with_older_names_is_traced_in_full() {
    let drive = "enum Drive{Idle,Steam|Zero{heat:f32},Oars(u8)}";
    let part = format!(
        "enum Part{{None|Zilch,Engine({drive}),Pair{{left:{drive},right:{drive}}},Hold(f32)}}"
    );
    assert_eq!(complete::<nested::Part>(), part);
    assert_eq!(
        complete::<nested::Ship>(),
        format!("struct Ship{{parts:seq<{part}>,spare:option<{drive}>,crew:i64}}")
    );
}

mod recursive {
    use super::*;
    #[derive(Deserialize)]
    pub enum Tree {
        #[serde(alias = "Zoom")]
        Node(Box<Tree>, Box<Tree>),
        #[serde(alias = "Zero")]
        Leaf(u8),
    }
}

/// One that holds itself, its first variant recursive, is traced in full too.
#[test]
fn a_recursive_enum_with_older_names_is_traced_in_full() {
    assert_eq!(
        complete::<recursive::Tree>(),
        "enum Tree{Node|Zoom(Tree,Tree),Leaf|Zero(u8)}"
    );
}

mod after_a_refusal {
    use super::*;

    /// A count that is never zero: it refuses the first number it is offered.
    pub struct Count(pub u32);

    impl<'de> Deserialize<'de> for Count {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            match u32::deserialize(deserializer)? {
                0 => Err(serde::de::Error::custom("a count is never zero")),
                count => Ok(Self(count)),
            }
        }
    }

    #[derive(Deserialize)]
    pub struct Fleet {
        pub ships: Count,
        pub drive: super::middle::Drive,
        pub boats: Count,
        pub spare: super::last::Drive,
    }

    /// The refusing value is inside the variants themselves.
    #[derive(Deserialize)]
    pub enum Order {
        #[serde(alias = "Zero")]
        Send(Count),
        Wait {
            turns: Count,
        },
        #[serde(alias = "Zoo")]
        Stop,
    }
}

/// A refused placeholder is told apart from a name past the last variant: the
/// value is offered another, before the enum, between two and in a variant.
#[test]
fn a_refused_placeholder_beside_older_names_is_answered_otherwise() {
    assert_eq!(
        complete::<after_a_refusal::Fleet>(),
        "struct Fleet{ships:u32,drive:enum Drive{Idle,Steam|Zero{heat:f32},Oars(u8)},\
         boats:u32,spare:enum Drive{Idle,Steam{heat:f32},Oars|Zero(u8)}}"
    );
    assert_eq!(
        complete::<after_a_refusal::Order>(),
        "enum Order{Send|Zero(u32),Wait{turns:u32},Stop|Zoo}"
    );
}

mod refused_for_good {
    use super::*;

    /// A text no placeholder is.
    pub struct Hex;

    impl<'de> Deserialize<'de> for Hex {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = String::deserialize(deserializer)?;
            match text.starts_with("#0") {
                true => Ok(Self),
                false => Err(serde::de::Error::custom("a colour is written #0rrggbb")),
            }
        }
    }

    #[derive(Deserialize)]
    pub enum Paint {
        #[serde(alias = "Zero")]
        Plain,
        Mixed {
            base: Hex,
        },
        Bare(u8),
    }
}

/// Older names hide nothing: a variant whose value refuses every placeholder
/// still leaves the trace incomplete, and its field is named, never as another variant's.
#[test]
fn a_variant_no_placeholder_reads_is_still_reported_beside_older_names() {
    let schema = schema_of::<refused_for_good::Paint>();
    assert!(!schema.is_complete(), "{schema}");
    let place = schema.stopped_at().expect("the field is named");
    assert!(place.contains("`base`"), "{place}");
    assert!(!place.contains("Zero"), "`Zero` holds no `base`: {place}");
}

mod adjacent {
    use super::*;
    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Signal {
        Off,
        #[serde(alias = "Zero")]
        Level(u32),
        Pair(u8, String),
    }
}

/// An adjacently tagged enum, which a saved value may hold, is traced in full too.
#[test]
fn an_adjacently_tagged_enum_with_an_older_name_is_traced_in_full() {
    assert_eq!(
        complete::<adjacent::Signal>(),
        "enum Signal{Off,Level|Zero(u32),Pair(tuple(u8,string))}"
    );
}

mod adjacent_nested {
    use super::*;

    /// Its older names are read before today's: serde sorts them.
    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Lamp {
        #[serde(alias = "Asleep", alias = "Zero")]
        Dark,
        Lit(super::middle::Drive),
        #[serde(alias = "Blink")]
        Flash(f32),
    }

    #[derive(Deserialize)]
    pub struct Street {
        pub name: String,
        pub lamp: Lamp,
        pub others: Vec<Lamp>,
        pub length: f64,
    }
}

/// Held in a struct, beside other fields and in a sequence, one holding another
/// enum with older names of its own.
#[test]
fn an_adjacently_tagged_enum_nested_in_a_struct_is_traced_in_full() {
    let lamp = "enum Lamp{Asleep|Dark|Zero,\
                Lit(enum Drive{Idle,Steam|Zero{heat:f32},Oars(u8)}),Blink|Flash(f32)}";
    assert_eq!(complete::<adjacent_nested::Lamp>(), lamp);
    assert_eq!(
        complete::<adjacent_nested::Street>(),
        format!("struct Street{{name:string,lamp:{lamp},others:seq<{lamp}>,length:f64}}")
    );
}

mod carries_more {
    use super::*;
    #[derive(Deserialize)]
    pub enum Drive {
        Idle,
        #[serde(alias = "Zero")]
        Steam {
            heat: f32,
        },
        Oars(u16),
    }
}
mod no_older_name {
    use super::*;
    #[derive(Deserialize)]
    pub enum Drive {
        Idle,
        Steam { heat: f32 },
        Oars(u8),
    }
}

/// What a variant carries is in the fingerprint of an enum with older names,
/// and an older name more is a change of its own.
#[test]
fn a_changed_variant_beside_an_older_name_changes_the_fingerprint() {
    assert_differ::<middle::Drive, carries_more::Drive>("the last variant's payload retyped");
    assert_differ::<middle::Drive, no_older_name::Drive>("an older name declared");
    assert_differ::<middle::Drive, last::Drive>("the older name given to another variant");
    assert_eq!(
        complete::<no_older_name::Drive>(),
        "enum Drive{Idle,Steam{heat:f32},Oars(u8)}",
        "without older names, each variant is beside what it carries"
    );
}
