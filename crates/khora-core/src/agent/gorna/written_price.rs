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

//! A price as a journal writes it: JSON holds no infinity and no NaN.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A price, with the infinite ones and NaN as variants of their own.
///
/// A free upgrade is priced infinite, and a round fed NaN prices its upgrades
/// so: the journal keeps what the round decided.
#[derive(Serialize, Deserialize)]
enum WrittenPrice {
    At(f32),
    Unbounded,
    BelowAll,
    NotANumber,
}

impl WrittenPrice {
    fn of(price: f32) -> Self {
        if price.is_nan() {
            Self::NotANumber
        } else if price == f32::INFINITY {
            Self::Unbounded
        } else if price == f32::NEG_INFINITY {
            Self::BelowAll
        } else {
            Self::At(price)
        }
    }

    fn value(self) -> f32 {
        match self {
            Self::At(price) => price,
            Self::Unbounded => f32::INFINITY,
            Self::BelowAll => f32::NEG_INFINITY,
            Self::NotANumber => f32::NAN,
        }
    }
}

/// Writes `price` as a [`WrittenPrice`].
pub(super) fn serialize<S: Serializer>(
    price: &Option<f32>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    price.map(WrittenPrice::of).serialize(serializer)
}

/// Reads a price back, refusing an absent one.
pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<f32>, D::Error> {
    Ok(Option::<WrittenPrice>::deserialize(deserializer)?.map(WrittenPrice::value))
}
