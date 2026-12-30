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

//! Whether a type holds an option MessagePack cannot tell from none: it writes both as nil.

use super::{Container, Fields, Format, Payload, Schema};

impl Schema {
    /// Returns whether a value can hold, at any depth, an option whose content may be nil.
    pub(super) fn blurs_absence(&self) -> bool {
        let held = self.containers.values().flat_map(formats_of);
        std::iter::once(&self.root)
            .chain(held)
            .any(|format| self.blurs(format))
    }

    /// Returns whether `format` holds such an option, out of the containers it names.
    fn blurs(&self, format: &Format) -> bool {
        match format {
            Format::Option(held) => self.may_be_nil(held) || self.blurs(held),
            Format::Seq(item) => self.blurs(item),
            Format::Map(key, value) => self.blurs(key) || self.blurs(value),
            Format::Tuple(items) => items.iter().any(|item| self.blurs(item)),
            Format::Primitive(_) | Format::Named(_) | Format::Unknown => false,
        }
    }

    /// Returns whether a value of `format` may be written as nil.
    fn may_be_nil(&self, format: &Format) -> bool {
        match format {
            Format::Option(_) => true,
            Format::Primitive(name) => *name == "unit",
            // A struct of one unnamed value is written as that value.
            Format::Named(key) => match self.containers.get(key) {
                Some(Container::Tuple(items)) => {
                    matches!(&items[..], [held] if self.may_be_nil(held))
                }
                _ => false,
            },
            _ => false,
        }
    }
}

/// Returns the formats of what `container` holds.
fn formats_of(container: &Container) -> Vec<&Format> {
    match container {
        Container::Unit => Vec::new(),
        Container::Tuple(items) => items.iter().collect(),
        Container::Struct(Fields { formats, .. }) => formats.iter().collect(),
        Container::Own { held, .. } => vec![held],
        Container::Enum { payloads, .. } => {
            let payloads = payloads.iter().flatten();
            let formats = payloads.flat_map(|payload| match payload {
                Payload::Unit => &[],
                Payload::Tuple(items) => &items[..],
                Payload::Struct(fields) => &fields.formats[..],
            });
            formats.collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde::{Deserialize, Serialize};

    use crate::scene::schema::schema_of;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Wrapped(Option<u32>);

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Marker;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Chain(Option<Box<Chain>>);

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Node {
        next: Option<Box<Node>>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Deep {
        In { list: Vec<(u8, Option<Wrapped>)> },
    }

    /// Fails unless `T` is said to blur absence exactly when `value` is not found again.
    #[track_caller]
    fn assert_told<T>(value: T)
    where
        T: Serialize + DeserializeOwned + PartialEq,
    {
        let written = rmp_serde::to_vec_named(&value).expect("it is written");
        let read: T = rmp_serde::from_slice(&written).expect("it reads");
        assert_eq!(schema_of::<T>().blurs_absence(), read != value);
    }

    /// **What is refused is what is lost**: an option whose content is written as nil.
    #[test]
    fn an_option_read_as_none_is_told() {
        assert_told(Some(None::<u32>));
        assert_told(Some(()));
        assert_told(Some(Wrapped(None)));
        assert_told(Chain(Some(Box::new(Chain(None)))));
        let list = vec![(1, Some(Wrapped(None)))];
        assert_told(Deep::In { list });

        assert_told(Some(Marker));
        assert_told(Some(vec![None::<u32>]));
        assert_told(Wrapped(None));
        let last = Box::new(Node { next: None });
        assert_told(Node { next: Some(last) });
    }
}
