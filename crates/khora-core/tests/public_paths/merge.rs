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

//! Compile-level guard over `khora_core::merge` (the rest of the crate is in
//! `main.rs` and its siblings).

use khora_core::merge::{Best, Counter, Gauge, MergeNumber, MergeRule, Tolerated};

fn is_value<T>()
where
    T: std::fmt::Debug
        + Copy
        + PartialEq
        + Default
        + serde::Serialize
        + serde::de::DeserializeOwned,
{
}

fn is_merge_number<T: MergeNumber>() {
    let _: Option<(i128, i128)> = T::RANGE;
}

fn is_tolerated<T: Tolerated>() {}

fn merge_rule_variants(x: &MergeRule) {
    match x {
        MergeRule::Keep => {}
        MergeRule::Relative => {}
        MergeRule::Highest => {}
        MergeRule::List => {}
    }
}

fn gauge_fields(x: &Gauge) {
    let Gauge { current, max } = x;
    let _: [&f32; 2] = [current, max];
}

/// The rules, the types that carry their own, and the two traits a field's key asks for.
#[test]
fn merge_paths_are_public() {
    let _ = merge_rule_variants as fn(&MergeRule);
    let _ = gauge_fields as fn(&Gauge);
    is_value::<Gauge>();
    is_value::<Counter>();
    is_value::<Best>();
    let _: fn(f32) -> Gauge = Gauge::full;
    let _: fn(&Gauge) -> f32 = Gauge::missing;
    let _: [fn(&mut Gauge, f32); 2] = [Gauge::lower, Gauge::raise];
    let _: (i64, f64) = (Counter(0).0, Best(0.0).0);

    is_merge_number::<i64>();
    is_merge_number::<u8>();
    is_merge_number::<f32>();
    is_merge_number::<f64>();

    is_tolerated::<f32>();
    is_tolerated::<f64>();
    is_tolerated::<khora_core::math::Vec2>();
    is_tolerated::<khora_core::math::Vec3>();
    is_tolerated::<khora_core::math::Vec4>();
    is_tolerated::<khora_core::math::Quaternion>();
    is_tolerated::<khora_core::math::LinearRgba>();
}
