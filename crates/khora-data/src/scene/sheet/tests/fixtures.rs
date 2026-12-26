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

//! The components the tests save: one per shape a value can take, one per rule.

use std::collections::BTreeMap;

use khora_core::ecs::entity::EntityId;
use khora_core::math::{AffineTransform, LinearRgba, Mat4, Quaternion, Ray, Vec2, Vec3, Vec4};
use khora_core::merge::{Best, Counter, Gauge};
use khora_macros::Component;
use serde::{Deserialize, Serialize};

/// One field of each saved type of the engine's math and merge modules.
#[derive(Debug, Clone, PartialEq, Component)]
#[component(domain = Spatial)]
pub(super) struct SheetEveryLeaf {
    pub(super) affine: AffineTransform,
    pub(super) colour: LinearRgba,
    pub(super) matrix: Mat4,
    pub(super) turn: Quaternion,
    pub(super) ray: Ray,
    pub(super) flat: Vec2,
    pub(super) point: Vec3,
    pub(super) four: Vec4,
    pub(super) gauge: Gauge,
    pub(super) counter: Counter,
    pub(super) best: Best,
}

impl Default for SheetEveryLeaf {
    fn default() -> Self {
        Self {
            affine: AffineTransform::IDENTITY,
            colour: LinearRgba::WHITE,
            matrix: Mat4::IDENTITY,
            turn: Quaternion::IDENTITY,
            ray: Ray::new(Vec3::ZERO, Vec3::X),
            flat: Vec2::ZERO,
            point: Vec3::ZERO,
            four: Vec4::ZERO,
            gauge: Gauge::default(),
            counter: Counter::default(),
            best: Best::default(),
        }
    }
}

/// Two numbers of a game's own, compared one by one.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct SheetStats {
    pub(super) armour: f32,
    pub(super) speed: f32,
}

/// The same numbers behind a newtype.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct SheetWrapped(pub(super) SheetStats);

/// A component that is a gauge.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Physics)]
pub(super) struct SheetHealth(pub(super) Gauge);

/// One struct looked into, the same behind a newtype, and one kept whole.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub(super) struct SheetPack {
    pub(super) open: SheetStats,
    pub(super) wrapped: SheetWrapped,
    #[component(whole)]
    pub(super) kept: SheetStats,
}

/// One field per rule and number type.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub(super) struct SheetPurse {
    #[component(merge = "relative")]
    pub(super) coins: i64,
    #[component(merge = "relative")]
    pub(super) arrows: u8,
    #[component(merge = "relative")]
    pub(super) seconds: u64,
    #[component(merge = "relative")]
    pub(super) weight: f32,
    #[component(merge = "highest")]
    pub(super) wave: u32,
    #[component(merge = "highest")]
    pub(super) height: f64,
    #[component(merge = "keep")]
    pub(super) title: String,
    pub(super) level: i32,
}

/// A creature's shape, one carrying a gauge.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(super) enum SheetForm {
    /// It carries nothing.
    #[default]
    Calm,
    /// It carries its rage.
    Beast { rage: Gauge, claws: i32 },
}

/// What a creature lives by.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct SheetVitals {
    pub(super) health: Gauge,
}

/// The types that carry their rule, nested in a struct and in an enum.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Physics)]
pub(super) struct SheetCreature {
    pub(super) vitals: SheetVitals,
    pub(super) form: SheetForm,
    pub(super) kills: Counter,
    pub(super) longest: Best,
}

/// A component that holds nothing: its presence is the value.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub(super) struct SheetMark;

/// One field per kind of value a file writes its own way.
#[derive(Debug, Clone, PartialEq, Component)]
#[component(domain = Spatial)]
pub(super) struct SheetEveryKind {
    pub(super) yes: bool,
    pub(super) tiny: u8,
    pub(super) negative: i32,
    pub(super) huge: u64,
    pub(super) single: f32,
    pub(super) double: f64,
    pub(super) minus_zero: f32,
    pub(super) letter: char,
    pub(super) text: String,
    pub(super) list: Vec<f32>,
    pub(super) pair: (i32, f32),
    pub(super) some: Option<i32>,
    pub(super) none: Option<i32>,
    pub(super) table: BTreeMap<String, i32>,
    pub(super) unit_variant: SheetForm,
    pub(super) variant: SheetForm,
    pub(super) wrapped: SheetWrapped,
    pub(super) friend: Option<EntityId>,
}

impl Default for SheetEveryKind {
    fn default() -> Self {
        Self {
            yes: true,
            tiny: 200,
            negative: -3,
            huge: u64::MAX,
            single: 0.1,
            double: 0.1,
            minus_zero: -0.0,
            letter: 'e',
            text: "a sheet".to_owned(),
            list: vec![0.3, 2.0, -1.5],
            pair: (4, 0.7),
            some: Some(5),
            none: None,
            table: BTreeMap::from([("one".to_owned(), 1), ("two".to_owned(), 2)]),
            unit_variant: SheetForm::Calm,
            variant: SheetForm::Beast {
                rage: Gauge {
                    current: 0.1,
                    max: 3.0,
                },
                claws: 10,
            },
            wrapped: SheetWrapped(SheetStats {
                armour: 1.0,
                speed: 0.2,
            }),
            friend: None,
        }
    }
}
