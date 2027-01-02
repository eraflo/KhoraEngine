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

//! Whether two values are the same one.

use super::digest::Digest;
use super::value::{Record, VariantPayload};
use crate::scene::record::RecordName;

/// Returns whether two values are the same value, floats by their bits.
///
/// So an unchanged `NaN` is no change and `0.0` becoming `-0.0` is one. Two maps
/// are the same when their entries are, in whichever order each was written.
pub(crate) fn same(a: &Record, b: &Record) -> bool {
    fn all(a: &[Record], b: &[Record]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
    }
    fn named(a: &[(RecordName, Record)], b: &[(RecordName, Record)]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|((x, a), (y, b))| x == y && same(a, b))
    }
    match (a, b) {
        (Record::F32(a), Record::F32(b)) => a.to_bits() == b.to_bits(),
        (Record::F64(a), Record::F64(b)) | (Record::Decimal(a), Record::Decimal(b)) => {
            a.to_bits() == b.to_bits()
        }
        (Record::Some(a), Record::Some(b)) => same(a, b),
        (Record::Seq(a), Record::Seq(b)) => all(a, b),
        (Record::Map(a), Record::Map(b)) => {
            let alike = |((ka, va), (kb, vb)): (&(Record, Record), &(Record, Record))| {
                same(ka, kb) && same(va, vb)
            };
            a.len() == b.len()
                && (a.iter().zip(b).all(alike) || by_key(a).into_iter().zip(by_key(b)).all(alike))
        }
        (Record::Struct { name: x, fields: a }, Record::Struct { name: y, fields: b }) => {
            x == y && named(a, b)
        }
        (
            Record::TupleStruct { name: x, fields: a },
            Record::TupleStruct { name: y, fields: b },
        ) => x == y && all(a, b),
        (Record::Newtype { name: x, value: a }, Record::Newtype { name: y, value: b }) => {
            x == y && same(a, b)
        }
        (
            Record::Variant {
                enum_name: e,
                variant: v,
                payload: a,
            },
            Record::Variant {
                enum_name: f,
                variant: w,
                payload: b,
            },
        ) => {
            e == f
                && v == w
                && match (a, b) {
                    (VariantPayload::Unit, VariantPayload::Unit) => true,
                    (VariantPayload::Newtype(a), VariantPayload::Newtype(b)) => same(a, b),
                    (VariantPayload::Tuple(a), VariantPayload::Tuple(b)) => all(a, b),
                    (VariantPayload::Struct(a), VariantPayload::Struct(b)) => named(a, b),
                    _ => false,
                }
        }
        _ => a == b,
    }
}

/// Returns a map's entries in an order of their own, not the one they were written in.
fn by_key(entries: &[(Record, Record)]) -> Vec<&(Record, Record)> {
    let mut entries: Vec<&(Record, Record)> = entries.iter().collect();
    entries.sort_by_cached_key(|(key, value)| [Digest::of(key), Digest::of(value)]);
    entries
}
