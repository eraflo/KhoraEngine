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

//! The components the merges are tried on: one per rule a value merges by.

use khora_core::ecs::entity::EntityId;
use khora_core::merge::{Best, Counter, Gauge};
use khora_core::problems::ProblemSeverity;
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use crate::ecs::FieldProblem;

/// Values by the rule each field declares.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial, formerly = "MergeOldPurse")]
pub(super) struct MergePurse {
    #[component(merge = "relative")]
    pub(super) coins: i64,
    #[component(merge = "relative")]
    pub(super) arrows: u8,
    #[component(merge = "relative")]
    pub(super) weight: f32,
    #[component(merge = "highest")]
    pub(super) wave: u32,
    pub(super) title: String,
    pub(super) level: i32,
}

/// Values whose type carries its rule.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Physics)]
pub(super) struct MergeLife {
    pub(super) health: Gauge,
    pub(super) kills: Counter,
    pub(super) longest: Best,
}

/// A creature's shape, some carrying values.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(super) enum MergeForm {
    /// It carries nothing.
    #[default]
    Calm,
    /// Two values, compared one by one.
    Beast { claws: i32, fur: i32 },
    /// One value of its own.
    Machine { volts: i32 },
}

/// A value that may hold others, beside one that may not.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Physics)]
pub(super) struct MergeCreature {
    pub(super) form: MergeForm,
    pub(super) age: i32,
}

/// A value that names an entity.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub(super) struct MergeFriend {
    pub(super) friend: Option<EntityId>,
}

/// A span whose ends must be in order.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial, check = MergeSpan::check)]
pub(super) struct MergeSpan {
    pub(super) least: f32,
    pub(super) greatest: f32,
    pub(super) label: String,
}

impl MergeSpan {
    /// A span from `least` to `greatest`, called `label`.
    pub(super) fn new(least: f32, greatest: f32, label: &str) -> Self {
        Self {
            least,
            greatest,
            label: label.to_owned(),
        }
    }

    fn check(&self) -> Vec<FieldProblem> {
        let problem = FieldProblem {
            field: "greatest",
            severity: ProblemSeverity::Error,
            message: "the ends are out of order".to_owned(),
        };
        (self.greatest < self.least)
            .then_some(problem)
            .into_iter()
            .collect()
    }
}
