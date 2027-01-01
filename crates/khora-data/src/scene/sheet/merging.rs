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

//! What a merge makes of a leaf the sheet and the level both moved.

use khora_core::merge::MergeRule;

use super::leaf_path::LeafPath;
use super::leaves::{BEST, COUNTER, GAUGE};
use super::parts::{self, has_parts, is_mergeable_list};
use super::rules::Rules;
use crate::scene::record::{same, Record, VariantPayload};

/// How one leaf merges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::scene) enum Merging {
    /// The sheet's value.
    Keep,
    /// The level's, plus what the sheet added; held to the ends given.
    Relative(Option<(i128, i128)>),
    /// The greater of the two.
    Highest,
    /// What is missing to be full is the sheet's.
    Gauge,
    /// Each element of a list, each field of a script's struct, by its own rule.
    Parts,
}

impl Merging {
    /// Returns how `value` merges at `path` of a component merged by `rules`.
    ///
    /// A type that carries its rule keeps it wherever it is.
    pub(in crate::scene) fn of(rules: Rules<'_>, path: &LeafPath, value: &Record) -> Self {
        match value {
            Record::Struct { name, .. } if name == GAUGE => return Self::Gauge,
            Record::Newtype { name, .. } if name == COUNTER => return Self::Relative(None),
            Record::Newtype { name, .. } if name == BEST => return Self::Highest,
            _ => {}
        }
        match rules.rule(path) {
            Some((MergeRule::Relative, range)) => Self::Relative(range),
            Some((MergeRule::Highest, _)) => Self::Highest,
            Some((MergeRule::List, _)) if is_mergeable_list(value) => Self::Parts,
            None | Some((MergeRule::List, _)) if has_parts(value) => Self::Parts,
            _ => Self::Keep,
        }
    }

    /// Returns whether it computes with the level's former value.
    pub(in crate::scene) fn needs_the_former(self) -> bool {
        matches!(self, Self::Relative(_) | Self::Gauge | Self::Parts)
    }

    /// Returns the leaf the sheet moved from `was` to `held`, over a level now at `today`.
    ///
    /// The flag says the two disagree and the sheet's was kept. A rule that
    /// cannot compute keeps the sheet's: `was` unknown, a value that is no
    /// number, a result that is not finite.
    pub(in crate::scene) fn merged(
        self,
        was: Option<&Record>,
        held: &Record,
        today: &Record,
    ) -> (Record, bool) {
        let computed = match self {
            Self::Keep => None,
            Self::Relative(range) => was
                .and_then(|was| relative(was, held, today, range))
                .map(|value| (value, false)),
            Self::Highest => highest(held, today).map(|value| (value, false)),
            Self::Gauge => was.and_then(|was| gauge(was, held, today)),
            Self::Parts => was.map(|was| parts::merged(was, held, today)),
        };
        computed.unwrap_or_else(|| (held.clone(), !same(held, today)))
    }
}

/// A number, at the width merges compute in.
#[derive(Clone, Copy)]
enum Number {
    Integer(i128),
    Float(f64),
}

fn relative(
    was: &Record,
    held: &Record,
    today: &Record,
    range: Option<(i128, i128)>,
) -> Option<Record> {
    let sum = match (number(was)?, number(held)?, number(today)?) {
        (Number::Integer(was), Number::Integer(held), Number::Integer(today)) => {
            let sum = today + (held - was);
            Number::Integer(range.map_or(sum, |(least, greatest)| sum.clamp(least, greatest)))
        }
        (Number::Float(was), Number::Float(held), Number::Float(today)) => {
            Number::Float(today + (held - was))
        }
        _ => return None,
    };
    with_number(today, sum)
}

fn highest(held: &Record, today: &Record) -> Option<Record> {
    let above = match (number(held)?, number(today)?) {
        (Number::Integer(held), Number::Integer(today)) => held > today,
        (Number::Float(held), Number::Float(today)) if held.is_finite() && today.is_finite() => {
            held > today
        }
        _ => return None,
    };
    Some(if above { held } else { today }.clone())
}

/// Returns the merged gauge, and whether both sides gave it another maximum.
fn gauge(was: &Record, held: &Record, today: &Record) -> Option<(Record, bool)> {
    let ([_, was_max], [current, held_max], [_, today_max]) =
        (amounts(was)?, amounts(held)?, amounts(today)?);
    let moved = held_max.to_bits() != was_max.to_bits();
    let max = if moved { held_max } else { today_max };
    let disagree = moved
        && today_max.to_bits() != was_max.to_bits()
        && today_max.to_bits() != held_max.to_bits();

    // Under the sheet's own maximum its amount stands as it is: what is missing
    // from a maximum past what a float counts by ones would not give it back.
    let left = if max.to_bits() == held_max.to_bits() {
        current
    } else {
        (f64::from(max) - (f64::from(held_max) - f64::from(current))) as f32
    };
    if left.is_nan() || max.is_nan() {
        return None;
    }
    let mut merged = today.clone();
    let Record::Struct { fields, .. } = &mut merged else {
        return None;
    };
    // Not `clamp`, which panics when the maximum is below 0.
    let amounts = [left.min(max).max(0.0), max];
    for ((_, value), amount) in fields.iter_mut().zip(amounts) {
        *value = Record::F32(amount);
    }
    Some((merged, disagree))
}

/// Returns a gauge's amount and maximum, `None` for what is no gauge.
fn amounts(record: &Record) -> Option<[f32; 2]> {
    match record {
        Record::Struct { fields, .. } => match fields.as_slice() {
            [(_, Record::F32(current)), (_, Record::F32(max))] => Some([*current, *max]),
            _ => None,
        },
        _ => None,
    }
}

fn number(record: &Record) -> Option<Number> {
    match record {
        Record::Newtype { value, .. } => number(value),
        // A script's.
        Record::Variant {
            payload: VariantPayload::Newtype(value),
            ..
        } => number(value),
        Record::I64(value) => Some(Number::Integer(i128::from(*value))),
        Record::U64(value) => Some(Number::Integer(i128::from(*value))),
        Record::F32(value) => Some(Number::Float(f64::from(*value))),
        Record::F64(value) => Some(Number::Float(*value)),
        _ => None,
    }
}

/// Returns `shape`, a number, holding `number`; `None` when it cannot.
fn with_number(shape: &Record, number: Number) -> Option<Record> {
    Some(match (shape, number) {
        (Record::Newtype { name, value }, number) => Record::Newtype {
            name: name.clone(),
            value: Box::new(with_number(value, number)?),
        },
        (
            Record::Variant {
                enum_name,
                variant,
                payload: VariantPayload::Newtype(value),
            },
            number,
        ) => Record::Variant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            payload: VariantPayload::Newtype(Box::new(with_number(value, number)?)),
        },
        (Record::I64(_), Number::Integer(value)) => {
            Record::I64(value.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
        }
        (Record::U64(_), Number::Integer(value)) => {
            Record::U64(value.clamp(0, i128::from(u64::MAX)) as u64)
        }
        (Record::F32(_), Number::Float(value)) if (value as f32).is_finite() => {
            Record::F32(value as f32)
        }
        (Record::F64(_), Number::Float(value)) if value.is_finite() => Record::F64(value),
        _ => return None,
    })
}
