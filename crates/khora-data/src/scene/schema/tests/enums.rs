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

//! Enums: every variant traced, an enum inside a variant included.

use super::*;

mod enum_base {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Off,
        Level(u8),
        Span(f32, f32),
        Area { w: f32, h: f32 },
    }
}
mod enum_gained {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Off,
        Level(u8),
        Span(f32, f32),
        Area { w: f32, h: f32 },
        Burst,
    }
}
mod enum_variant_renamed {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Idle,
        Level(u8),
        Span(f32, f32),
        Area { w: f32, h: f32 },
    }
}
mod enum_first_payload {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Off,
        Level(u16),
        Span(f32, f32),
        Area { w: f32, h: f32 },
    }
}
mod enum_last_payload {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Off,
        Level(u8),
        Span(f32, f32),
        Area { w: f32, h: f64 },
    }
}
mod enum_variant_kind {
    use super::*;
    #[derive(Deserialize)]
    pub enum Mode {
        Off(u8),
        Level(u8),
        Span(f32, f32),
        Area { w: f32, h: f32 },
    }
}

/// An enum that gains or renames a variant, or whose variant carries something else, differs.
///
/// The last variant is changed too, so the tracer must visit every variant.
#[test]
fn a_changed_variant_changes_the_fingerprint() {
    assert_differ::<enum_base::Mode, enum_gained::Mode>("a variant gained");
    assert_differ::<enum_base::Mode, enum_variant_renamed::Mode>("a variant renamed");
    assert_differ::<enum_base::Mode, enum_first_payload::Mode>("a newtype payload retyped");
    assert_differ::<enum_base::Mode, enum_last_payload::Mode>("the last variant's field retyped");
    assert_differ::<enum_base::Mode, enum_variant_kind::Mode>("a unit variant became newtype");
}

mod enum_in_variant_base {
    use super::*;
    #[derive(Deserialize)]
    pub enum Inner {
        Plain(u8),
        Last(u8),
    }
    #[derive(Deserialize)]
    pub enum Outer {
        First(u8),
        Holds(Inner),
    }
}
mod enum_in_variant_changed {
    use super::*;
    #[derive(Deserialize)]
    pub enum Inner {
        Plain(u8),
        Last(u64),
    }
    #[derive(Deserialize)]
    pub enum Outer {
        First(u8),
        Holds(Inner),
    }
}

/// An enum carried by a variant of another is traced in every variant: its
/// last one's payload changes the fingerprint, or the trace is incomplete.
#[test]
fn an_enum_inside_a_variant_traces_every_variant() {
    let schema = schema_of::<enum_in_variant_base::Outer>();
    assert!(
        !schema.is_complete() || schema.to_string().contains("Last(u8)"),
        "a variant left untraced in a complete schema: {schema}"
    );
    assert_differ::<enum_in_variant_base::Outer, enum_in_variant_changed::Outer>(
        "the last variant of an enum inside a variant",
    );
}

/// The canonical text of an enum names every variant, in order, with what it
/// carries.
#[test]
fn an_enum_traces_every_variant() {
    assert_eq!(
        schema_of::<enum_base::Mode>().to_string(),
        "enum Mode{Off,Level(u8),Span(f32,f32),Area{w:f32,h:f32}}"
    );
}
