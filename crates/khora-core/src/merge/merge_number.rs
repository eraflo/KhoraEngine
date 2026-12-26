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

//! [`MergeNumber`], the numbers a merge can compute with.

/// A number a merge can add up or compare.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a number a merge can compute with",
    label = "only an integer, `f32` or `f64` takes `merge = \"relative\"` or `merge = \"highest\"`"
)]
pub trait MergeNumber {
    /// The smallest and greatest values of an integer type; `None` for a float.
    const RANGE: Option<(i128, i128)>;
}

/// Implements [`MergeNumber`] for integer types, each with its own ends.
macro_rules! integers {
    ($($integer:ty),* $(,)?) => {
        $(impl MergeNumber for $integer {
            const RANGE: Option<(i128, i128)> =
                Some((<$integer>::MIN as i128, <$integer>::MAX as i128));
        })*
    };
}

integers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl MergeNumber for f32 {
    const RANGE: Option<(i128, i128)> = None;
}

impl MergeNumber for f64 {
    const RANGE: Option<(i128, i128)> = None;
}

#[cfg(test)]
mod tests {
    use super::MergeNumber;

    /// Each integer type gives its own ends, a float none.
    #[test]
    fn an_integer_gives_its_ends_and_a_float_none() {
        assert_eq!(<i8 as MergeNumber>::RANGE, Some((-128, 127)));
        assert_eq!(<u8 as MergeNumber>::RANGE, Some((0, 255)));
        assert_eq!(<i16 as MergeNumber>::RANGE, Some((-32_768, 32_767)));
        assert_eq!(<u16 as MergeNumber>::RANGE, Some((0, 65_535)));
        assert_eq!(
            <i32 as MergeNumber>::RANGE,
            Some((-2_147_483_648, 2_147_483_647))
        );
        assert_eq!(<u32 as MergeNumber>::RANGE, Some((0, 4_294_967_295)));
        let signed = Some((-9_223_372_036_854_775_808, 9_223_372_036_854_775_807));
        let unsigned = Some((0, 18_446_744_073_709_551_615));
        assert_eq!(<i64 as MergeNumber>::RANGE, signed);
        assert_eq!(<u64 as MergeNumber>::RANGE, unsigned);
        assert_eq!(
            <isize as MergeNumber>::RANGE,
            Some((isize::MIN as i128, isize::MAX as i128))
        );
        assert_eq!(<usize as MergeNumber>::RANGE, Some((0, usize::MAX as i128)));
        assert_eq!(<f32 as MergeNumber>::RANGE, None);
        assert_eq!(<f64 as MergeNumber>::RANGE, None);
    }
}
