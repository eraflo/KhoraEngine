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

//! Whether two values are near enough to be one.

use super::leaf_path::LeafPath;
use super::leaves::rule_at;
use crate::scene::component_registration::FieldMerge;
use crate::scene::record::Record;

/// Returns whether the leaf at `path` of a component that declares `rules` moved
/// by no more than its field tolerates.
pub(super) fn is_a_nudge(
    rules: &[FieldMerge],
    path: &LeafPath,
    below: &Record,
    now: &Record,
) -> bool {
    rule_at(rules, path)
        .is_some_and(|rule| rule.tolerance > 0.0 && within(below, now, rule.tolerance))
}

/// Returns whether `now` is within `tolerance` of `below`.
///
/// Each number of the value is measured alone, a rotation as the angle between
/// the two, in radians, and by its length, which a script may have changed. A
/// number that is not finite is near none.
fn within(below: &Record, now: &Record, tolerance: f64) -> bool {
    match (below, now) {
        (Record::F32(a), Record::F32(b)) => near(f64::from(*a), f64::from(*b), tolerance),
        (Record::F64(a), Record::F64(b)) => near(*a, *b, tolerance),
        (Record::Struct { name, fields }, Record::Struct { fields: now, .. }) => {
            if let ("Quaternion", Some(a), Some(b)) =
                (name.as_str(), rotation(fields), rotation(now))
            {
                return angle(a, b) <= tolerance && near(length(a), length(b), tolerance);
            }
            fields.len() == now.len()
                && fields
                    .iter()
                    .zip(now)
                    .all(|((_, a), (_, b))| within(a, b, tolerance))
        }
        _ => false,
    }
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

fn rotation(fields: &[(String, Record)]) -> Option<[f64; 4]> {
    let number = |index: usize| match fields.get(index) {
        Some((_, Record::F32(value))) => Some(f64::from(*value)),
        _ => None,
    };
    Some([number(0)?, number(1)?, number(2)?, number(3)?])
}

fn length(rotation: [f64; 4]) -> f64 {
    rotation.iter().map(|part| part * part).sum::<f64>().sqrt()
}

/// Returns the angle from rotation `a` to `b`, in radians: `NaN` when either is none.
///
/// From the sine and the cosine of the half angle: the cosine alone, as `acos`
/// reads it, cannot tell angles this small apart. `q` and `-q` are one rotation.
fn angle([ax, ay, az, aw]: [f64; 4], [bx, by, bz, bw]: [f64; 4]) -> f64 {
    let x = aw * bx - ax * bw - ay * bz + az * by;
    let y = aw * by - ay * bw - az * bx + ax * bz;
    let z = aw * bz - az * bw - ax * by + ay * bx;
    let cosine = ax * bx + ay * by + az * bz + aw * bw;
    let sine = (x * x + y * y + z * z).sqrt();
    if sine == 0.0 && cosine == 0.0 {
        return f64::NAN;
    }
    2.0 * sine.atan2(cosine.abs())
}
